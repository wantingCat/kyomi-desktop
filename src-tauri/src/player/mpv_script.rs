use super::*;

pub fn ensure_kura_mpv_script(data_dir: &std::path::Path) -> Result<PathBuf> {
    let dir = data_dir.join("scripts");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("kura-theme.lua");

    const SCRIPT: &str = r#"-- Kura MPV Theme & Integration Script
-- Provides Kura-styled OSD notifications, clickable ASS skip button, OP/ED skipping, and subtitle adjustments.

local mp = require 'mp'

-- Palette (ASS Color format: &HBBGGRR& or &HAABBGGRR&, Tokyo Night)
-- Violet: #8B5CF6 -> &HF65C8B&
-- Night:  #0E101A -> &H1A100E&
-- Slate:  #E2E8F0 -> &HF0E8E2&
-- White:  #FFFFFF -> &HFFFFFF&

local skip_overlay = nil
if mp.create_osd_overlay then
    skip_overlay = mp.create_osd_overlay("ass-events")
    skip_overlay.res_x = 1920
    skip_overlay.res_y = 1080
end

-- Resolved OP/ED ranges used by the button.
local op_start, op_end, ed_start, ed_end = nil, nil, nil, nil
-- Source data. Priority: named chapters (from the file itself) > AniSkip > 90s chapter heuristic.
local ch = {}
local ask = {}
local chapters_scanned = false
local current_button = nil
local is_hovered = false
local mouse_bound = false
local btn_box = nil -- {x1, y1, x2, y2} in overlay coordinates

local update_state = nil

local function norm(title)
    return string.lower(title or ""):gsub("^%s*(.-)%s*$", "%1")
end

local function is_intro(title)
    local s = norm(title)
    if s == "" then return false end
    if s == "intro" or s == "avant" or s == "teaser" or s == "recap" or s == "cold open" then return true end
    return string.find(s, "prolog") ~= nil or string.find(s, "cold open") ~= nil or
           string.find(s, "avant") ~= nil or string.find(s, "アバン") ~= nil or
           string.find(s, "previously") ~= nil or string.find(s, "recap") ~= nil or
           string.find(s, "pre%-op") ~= nil or string.find(s, "preop") ~= nil
end

local function is_op(title)
    local s = norm(title)
    if s == "" or is_intro(s) then return false end
    if s == "op" or s == "ncop" or s == "opening" or s == "オープニング" then return true end
    if string.find(s, "^op[%s%d%-_]") or string.find(s, "[%s%-_%(%[]op[%s%d%-_%)%]]") or string.find(s, "[%s%-_%(%[]op$") then return true end
    if string.find(s, "opening") or string.find(s, "ncop") or string.find(s, "theme song") or string.find(s, "オープニング") then return true end
    return false
end

local function is_ed(title)
    local s = norm(title)
    if s == "" or is_intro(s) then return false end
    if s == "ed" or s == "nced" or s == "ending" or s == "エンディング" then return true end
    if string.find(s, "^ed[%s%d%-_]") or string.find(s, "[%s%-_%(%[]ed[%s%d%-_%)%]]") or string.find(s, "[%s%-_%(%[]ed$") then return true end
    if string.find(s, "ending") or string.find(s, "nced") or string.find(s, "credits") or string.find(s, "エンディング") then return true end
    return false
end

-- A real OP/ED song is roughly 1-3 minutes. Anything else is almost certainly a prologue, recap or a mislabelled chapter.
local function plausible(s, e)
    return s and e and e > s and (e - s) >= 30 and (e - s) <= 200
end

local function resolve()
    op_start, op_end, ed_start, ed_end = nil, nil, nil, nil
    if ch.op_named then
        op_start, op_end = ch.op_s, ch.op_e
    elseif plausible(ask.op_s, ask.op_e) then
        op_start, op_end = ask.op_s, ask.op_e
    elseif ch.op_s then
        op_start, op_end = ch.op_s, ch.op_e
    end
    if ch.ed_named then
        ed_start, ed_end = ch.ed_s, ch.ed_e
    elseif plausible(ask.ed_s, ask.ed_e) then
        ed_start, ed_end = ask.ed_s, ask.ed_e
    elseif ch.ed_s then
        ed_start, ed_end = ch.ed_s, ch.ed_e
    end
end

local function chapter_span(i, ch_count, dur)
    local time = mp.get_property_number(string.format("chapter-list/%d/time", i), 0.0)
    local next_time = nil
    if i + 1 < ch_count then
        next_time = mp.get_property_number(string.format("chapter-list/%d/time", i + 1), nil)
    elseif dur > 0 then
        next_time = dur
    end
    return time, next_time
end

local function scan_chapters()
    ch = {}
    local ch_count = mp.get_property_number("chapters", 0)
    local dur = mp.get_property_number("duration", 0.0)

    -- Phase 1: chapters explicitly named Opening / Ending.
    for i = 0, ch_count - 1 do
        local title = mp.get_property(string.format("chapter-list/%d/title", i), "")
        local time, next_time = chapter_span(i, ch_count, dur)
        if plausible(time, next_time) then
            if is_op(title) and not ch.op_s then
                ch.op_s, ch.op_e, ch.op_named = time, next_time, true
            elseif is_ed(title) and not ch.ed_s then
                ch.ed_s, ch.ed_e, ch.ed_named = time, next_time, true
            end
        end
    end

    -- Phase 2: generic chapters ("Chapter 1", ...). OP/ED songs are ~90s (85-95s).
    -- A ~90s prologue can sit right before the OP, so when several 90s chapters exist in the
    -- first half, prefer one that doesn't start at 0:00 (the cold open is always first).
    if (not ch.op_s or not ch.ed_s) and ch_count > 0 and dur > 0 then
        local op_cands = {}
        for i = 0, ch_count - 1 do
            local title = mp.get_property(string.format("chapter-list/%d/title", i), "")
            if not is_intro(title) then
                local time, next_time = chapter_span(i, ch_count, dur)
                if next_time then
                    local len = next_time - time
                    if len >= 85 and len <= 95 then
                        if time < dur * 0.5 then
                            table.insert(op_cands, { s = time, e = next_time })
                        elseif not ch.ed_s then
                            ch.ed_s, ch.ed_e = time, next_time
                        end
                    end
                end
            end
        end
        if not ch.op_s and #op_cands > 0 then
            local pick = op_cands[1]
            if pick.s < 1.0 and op_cands[2] then pick = op_cands[2] end
            ch.op_s, ch.op_e = pick.s, pick.e
        end
    end

    chapters_scanned = (ch_count > 0 or dur > 0)
    resolve()
end

-- IPC Script Message from Kura (AniSkip timestamps, already matched to this file's length)
mp.register_script_message("kura-skip-times", function(op_s, op_e, ed_s, ed_e)
    ask = { op_s = tonumber(op_s), op_e = tonumber(op_e), ed_s = tonumber(ed_s), ed_e = tonumber(ed_e) }
    resolve()
    if update_state then update_state() end
end)

-- ---------------------------------------------------------------------------
-- Skip button: rounded comic "sticker" pill, bottom-right, with a TAB key chip.
-- ---------------------------------------------------------------------------
local function rrect(w, h, r)
    return string.format(
        "m %d 0 l %d 0 b %d 0 %d %d %d %d l %d %d b %d %d %d %d %d %d l %d %d b %d %d 0 %d 0 %d l 0 %d b 0 %d %d 0 %d 0",
        r, w - r, w - r / 2, w, r / 2, w, r, w, h - r, w, h - r / 2, w - r / 2, h, w - r, h,
        r, h, r / 2, h, h - r / 2, h - r, r, r / 2, r / 2, r)
end

local function render_button()
    if not skip_overlay or not current_button then return end

    -- Keep the pill's proportions on any window shape: fixed height space, width follows aspect.
    local d = mp.get_property_native("osd-dimensions")
    local res_x = 1920
    if d and d.w and d.h and d.w > 0 and d.h > 0 then
        res_x = math.floor(1080 * d.w / d.h + 0.5)
    end
    skip_overlay.res_x = res_x
    skip_overlay.res_y = 1080

    local label = "SKIP " .. current_button:upper()
    local h = 66
    local icon_w, chip_w, chip_h = 26, 58, 32
    -- pad | icon | gap | label | gap | chip | pad   (bold caps at fs30 ≈ 18px per char)
    local w = 26 + icon_w + 16 + #label * 18 + 22 + chip_w + 16
    local x = res_x - 60 - w
    local y = 1080 - 130 - h
    btn_box = { x, y, x + w, y + h }

    local fill, text, chip_fill, chip_text
    if is_hovered then
        fill, text, chip_fill, chip_text = "&HF65C8B&", "&H1A100E&", "&H1A100E&", "&HF0E8E2&"
    else
        fill, text, chip_fill, chip_text = "&H1A100E&", "&HF0E8E2&", "&HF65C8B&", "&H1A100E&"
    end

    local chip_x = x + w - 16 - chip_w
    local chip_y = y + (h - chip_h) / 2
    local icon_x = x + 26
    local icon_y = y + (h - 22) / 2

    local events = {
        -- Pill body with violet outline and a clean offset shadow.
        string.format("{\\an7\\pos(%d,%d)\\bord3.5\\shad6\\1c%s\\1a&H10&\\3c&HF65C8B&\\4c&H1A100E&\\4a&H40&\\p1}%s{\\p0}",
            x, y, fill, rrect(w, h, 18)),
        -- Fast-forward icon drawn as vectors (no font glyph needed).
        string.format("{\\an7\\pos(%d,%d)\\bord0\\shad0\\1c%s\\p1}m 0 0 l 13 11 l 0 22 m 13 0 l 26 11 l 13 22{\\p0}",
            icon_x, icon_y, chip_fill == "&HF65C8B&" and "&HF65C8B&" or text),
        -- Label.
        string.format("{\\an4\\pos(%d,%d)\\bord0\\shad0\\b1\\fs30\\fsp1\\1c%s}%s",
            icon_x + icon_w + 16, y + h / 2, text, label),
        -- TAB key chip.
        string.format("{\\an7\\pos(%d,%d)\\bord0\\shad0\\1c%s\\p1}%s{\\p0}",
            chip_x, chip_y, chip_fill, rrect(chip_w, chip_h, 8)),
        string.format("{\\an5\\pos(%d,%d)\\bord0\\shad0\\b1\\fs18\\fsp1\\1c%s}TAB",
            chip_x + chip_w / 2, chip_y + chip_h / 2, chip_text),
    }
    skip_overlay.data = table.concat(events, "\n")
    skip_overlay:update()
end

local function show_button(label)
    if not skip_overlay then return end
    if current_button == label then return end
    current_button = label
    render_button()
end

local function hide_button()
    if not skip_overlay then return end
    if current_button ~= nil then
        current_button = nil
        is_hovered = false
        btn_box = nil
        if mouse_bound then
            mp.remove_key_binding("kura_skip_click")
            mouse_bound = false
        end
        skip_overlay:remove()
    end
end

-- mp.osd_message only parses ASS styling when prefixed with osd-ass-cc/0; without it the raw
-- {\an8...} tags were printed on screen.
local function osd_ass(text, dur)
    mp.osd_message(mp.get_property_osd("osd-ass-cc/0") .. text, dur)
end

local function ass_escape(s)
    return (s:gsub("\\", "\\\226\129\160"):gsub("{", "\\{"):gsub("\n", " "))
end

local function osd(msg)
    osd_ass("{\\an9\\b1\\fs20\\bord2.5\\shad0\\3c&H1A100E&\\1c&HF65C8B&}" .. msg, 2.0)
end

local function trigger_skip()
    local pos = mp.get_property_number("time-pos", 0.0)

    if op_start and op_end and pos >= (op_start - 2) and pos < op_end then
        mp.commandv("seek", op_end + 0.5, "absolute", "exact")
        osd("Skipped Opening")
    elseif ed_start and ed_end and pos >= (ed_start - 2) and pos < ed_end then
        mp.commandv("seek", ed_end, "absolute", "exact")
        osd("Skipped Ending")
    else
        -- No known OP/ED here: plain song-length jump.
        mp.commandv("seek", 85, "relative", "exact")
        osd("Skipped +85s")
    end

    hide_button()
    if update_state then update_state() end
end

local function set_hover(v)
    if is_hovered == v then return end
    is_hovered = v
    render_button()
    if v and not mouse_bound then
        mp.add_forced_key_binding("MBTN_LEFT", "kura_skip_click", trigger_skip)
        mouse_bound = true
    elseif not v and mouse_bound then
        mp.remove_key_binding("kura_skip_click")
        mouse_bound = false
    end
end

local function check_mouse()
    if not current_button or not btn_box then
        set_hover(false)
        return
    end

    local m = mp.get_property_native("mouse-pos")
    local d = mp.get_property_native("osd-dimensions")
    if not m or not d or not m.hover or not d.w or d.w == 0 or d.h == 0 then
        set_hover(false)
        return
    end

    -- The overlay spans the whole window (not just the video area), so map against the window.
    local ox = (m.x / d.w) * skip_overlay.res_x
    local oy = (m.y / d.h) * 1080
    local b = btn_box
    set_hover(ox >= b[1] and ox <= b[3] and oy >= b[2] and oy <= b[4])
end

update_state = function()
    if not chapters_scanned then
        scan_chapters()
    end

    local pos = mp.get_property_number("time-pos", nil)
    if not pos then
        hide_button()
        return
    end

    -- Only show the button while actually inside the OP/ED, never during a prologue / cold open.
    if op_start and op_end and pos >= (op_start - 1) and pos < (op_end - 1) then
        show_button("Opening")
    elseif ed_start and ed_end and pos >= (ed_start - 1) and pos < (ed_end - 1) then
        show_button("Ending")
    else
        hide_button()
    end
end

mp.observe_property("osd-dimensions", "native", function()
    if current_button then render_button() end
end)

-- The last chapter's length depends on the duration, which can arrive after file-loaded.
mp.observe_property("duration", "number", function()
    chapters_scanned = false
end)

-- 1. Styled "Now Playing" Banner on file start
mp.register_event("file-loaded", function()
    ask = {}
    chapters_scanned = false
    hide_button()
    scan_chapters()
    update_state()
    local title = mp.get_property("media-title", "")
    if title ~= "" then
        osd_ass("{\\an7\\b1\\fs17\\bord2.5\\shad0\\3c&H1A100E&\\1c&HF65C8B&}KURA  {\\b0\\fs15\\1c&HF0E8E2&}" .. ass_escape(title), 3.5)
    end
end)

-- 2. Subtitle Delay Shortcuts: 'z' (-100ms) and 'x' (+100ms)
local function sub_delay(step)
    local d = mp.get_property_number("sub-delay", 0.0) + step
    mp.set_property_number("sub-delay", d)
    local ms = math.floor(d * 1000 + 0.5)
    osd_ass(string.format("{\\an8\\b1\\fs18\\bord2.5\\shad0\\3c&H1A100E&\\1c&HF65C8B&}SUBTITLE DELAY  {\\1c&HF0E8E2&}%+d ms", ms), 1.5)
end
mp.add_forced_key_binding("z", "kura_sub_delay_down", function() sub_delay(-0.1) end)
mp.add_forced_key_binding("x", "kura_sub_delay_up", function() sub_delay(0.1) end)

-- 3. Smart OP/ED Skip on 'Tab'
mp.add_forced_key_binding("Tab", "kura_skip_oped", trigger_skip)

-- Continuously observe time-pos, chapter, and mouse-pos
mp.observe_property("time-pos", "number", update_state)
mp.observe_property("chapter", "number", update_state)
mp.observe_property("mouse-pos", "native", check_mouse)
"#;

    std::fs::write(&path, SCRIPT)?;
    Ok(path)
}
