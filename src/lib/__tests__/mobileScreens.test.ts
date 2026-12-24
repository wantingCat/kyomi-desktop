// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { app } from "../app.svelte";
import type { MediaDetail } from "../api";
import Settings from "../../routes/settings/IntegrationsSettings.svelte";
import Picker from "../components/MobileTransferModal.svelte";

const phone = {
  baseUrl: "http://127.0.0.1:8080", reachable: true, protocolVersion: 2,
  series: [], seriesCount: 0, dictionaryCount: 0, totalFormatted: "0 MB",
};
const warning = "AniList linking failed. Please reconnect.";
const button = (label: string) => Array.from(document.querySelectorAll("button"))
  .find(b => b.textContent?.includes(label));

afterEach(() => {
  clearMocks();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

it.each(["settings", "picker"])("%s displays partial sync results", async (screen) => {
  let installed = 0;
  const failure = "Synced 1 dictionaries. 1 failed. cancel.zip: HTTP 400";
  mockIPC(cmd => {
    switch (cmd) {
      case "mobile_discover": return phone;
      case "mobile_discover_all": return [phone];
      case "mobile_sync_state": return {
        protocolVersion: 2, pulledProgress: 2, pushedProgress: 3, pulledWords: 4, pushedWords: 5,
        linkedAnilist: false, anilistWarning: warning,
      };
      case "mobile_transfer_dictionaries":
        installed = 1;
        throw new Error(failure);
      case "mobile_status": return { ...phone, dictionaryCount: installed };
      default: return {};
    }
  }, { shouldMockEvents: true });
  const toast = vi.spyOn(app, "toast").mockImplementation(() => {});
  const target = document.body.appendChild(document.createElement("div"));
  const view = screen === "settings" ? mount(Settings, { target }) : mount(Picker, {
    target, props: {
      detail: { episodeList: [] } as unknown as MediaDetail,
      title: "Show", onclose: () => {},
    },
  });
  try {
    if (screen === "settings") button("Find Device")!.click();
    await vi.waitFor(() => expect(button("Sync Progress & Words")).toBeDefined());
    button("Sync Progress & Words")!.click();
    await vi.waitFor(() => expect(toast).toHaveBeenCalledWith(
      expect.stringContaining(warning), "warn", 10000,
    ));
    expect(toast.mock.calls.at(-1)?.[0]).toContain("progress (\u21932 / \u21913)");
    if (screen === "picker") expect(target.textContent).toContain(warning);

    button("Send Yomitan Dicts")!.click();
    await vi.waitFor(() => expect(target.textContent).toContain(
      screen === "picker" ? "1 Yomitan dict" : "1 dictionary installed",
    ));
    expect(app.mobileTransfer.lastError).toContain(failure);
    expect(app.mobileTransfer.active).toBe(false);
    expect(toast).toHaveBeenCalledWith(expect.stringContaining(failure), "error", 7000);
  } finally {
    await unmount(view);
  }
});

it("offers verified phones before discovery ends and preserves the choice", async () => {
  const tablet = { ...phone, baseUrl: "http://127.0.0.1:8088", deviceName: "Tablet" };
  let finish!: () => void;
  const pending = new Promise<void>(resolve => { finish = resolve; });
  mockIPC(async (cmd, args) => {
    if (cmd !== "mobile_discover_all") return {};
    const { onDevices } = args as { onDevices: { onmessage: (list: unknown[]) => void } };
    onDevices.onmessage([phone, tablet]);
    await pending;
    return [phone, tablet, { ...phone, baseUrl: "http://127.0.0.1:8765", deviceName: "Later" }];
  }, { shouldMockEvents: true });
  const target = document.body.appendChild(document.createElement("div"));
  const view = mount(Picker, {
    target, props: {
      detail: { episodeList: [] } as unknown as MediaDetail,
      title: "Show", onclose: () => {},
    },
  });
  try {
    await vi.waitFor(() => expect(button("Tablet")).toBeDefined());
    button("Tablet")!.click();
    finish();
    await vi.waitFor(() => expect(button("Later")).toBeDefined());
    expect(target.querySelector(".dev-pill.active")?.textContent).toContain("Tablet");
    expect(button("Send Yomitan Dicts")?.disabled).toBe(false);
  } finally {
    finish();
    await unmount(view);
  }
});

it("a late status after an episode transfer cannot switch the selected device", async () => {
  const tablet = { ...phone, baseUrl: "http://127.0.0.1:8088", deviceName: "Tablet" };
  let finish!: () => void;
  const pending = new Promise<void>(resolve => { finish = resolve; });
  const status = vi.fn(async () => { await pending; return phone; });
  mockIPC(async cmd => {
    switch (cmd) {
      case "mobile_discover_all": return [phone, tablet];
      case "mobile_transfer_episodes": return { uploadedFiles: 1, skippedFiles: 0 };
      case "mobile_status": return status();
      default: return {};
    }
  }, { shouldMockEvents: true });
  vi.spyOn(app, "toast").mockImplementation(() => {});
  const target = document.body.appendChild(document.createElement("div"));
  const view = mount(Picker, {
    target, props: {
      detail: { anilistId: 10, episodeList: [{
        epKey: "1", number: 1, files: [{ fileName: "show.mkv", size: 10, path: "show.mkv" }], subtitles: [],
      }] } as unknown as MediaDetail,
      title: "Show", onclose: () => {},
    },
  });
  try {
    await vi.waitFor(() => expect(button("Tablet")).toBeDefined());
    button("Send 1 Episode")!.click();
    await vi.waitFor(() => expect(status).toHaveBeenCalled());
    button("Tablet")!.click();
    finish();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(target.querySelector(".dev-pill.active")?.textContent).toContain("Tablet");
  } finally {
    finish();
    await unmount(view);
  }
});

it("shows how many imports finished before stopping the dictionary queue", async () => {
  const summary = "Dictionary transfer cancelled. 1 confirmed, 0 failed.";
  mockIPC(cmd => {
    if (cmd === "mobile_transfer_dictionaries") throw new Error(summary);
    return {};
  });
  const toast = vi.spyOn(app, "toast").mockImplementation(() => {});
  await app.startMobileDictTransfer(phone.baseUrl);
  expect(app.mobileTransfer.active).toBe(false);
  expect(app.mobileTransfer.lastNote).toBe(summary);
  expect(app.mobileTransfer.lastError).toBeNull();
  expect(toast).toHaveBeenCalledWith(summary, "info", 6500);
});


it.each(["settings", "picker"])("%s retains counts and both errors on partial sync", async screen => {
  mockIPC(cmd => {
    switch (cmd) {
      case "mobile_discover": return phone;
      case "mobile_discover_all": return [phone];
      case "mobile_sync_state": return {
        protocolVersion: 2, pulledProgress: 2, pushedProgress: 3, pulledWords: 0, pushedWords: 0,
        linkedAnilist: false, anilistWarning: warning, syncError: "Could not read saved words.",
      };
      case "mobile_status": return phone;
      default: return {};
    }
  }, { shouldMockEvents: true });
  const toast = vi.spyOn(app, "toast").mockImplementation(() => {});
  const target = document.body.appendChild(document.createElement("div"));
  const view = screen === "settings" ? mount(Settings, { target }) : mount(Picker, {
    target, props: {
      detail: { episodeList: [] } as unknown as MediaDetail, title: "Show", onclose: () => {},
    },
  });
  try {
    if (screen === "settings") button("Find Device")!.click();
    await vi.waitFor(() => expect(button("Sync Progress & Words")).toBeDefined());
    button("Sync Progress & Words")!.click();
    await vi.waitFor(() => expect(toast).toHaveBeenCalledWith(
      expect.stringContaining("Could not read saved words."), "error", 10000,
    ));
    const message = toast.mock.calls.at(-1)?.[0];
    expect(message).toContain(warning);
    expect(message).toContain("progress (\u21932 / \u21913)");
  } finally {
    await unmount(view);
  }
});

it("retains partial results after automatic episode sync", async () => {
  const failure = "Could not read saved words.";
  mockIPC(cmd => {
    if (cmd !== "mobile_transfer_episodes") return {};
    return {
      uploadedFiles: 1, skippedFiles: 0, syncError: failure,
      syncReport: {
        protocolVersion: 2, pulledProgress: 1, pushedProgress: 3, pulledWords: 0, pushedWords: 0,
        linkedAnilist: false, anilistWarning: warning, syncError: failure,
      },
    };
  });
  const toast = vi.spyOn(app, "toast").mockImplementation(() => {});
  await app.startMobileEpisodeTransfer({
    detail: { anilistId: 10 } as MediaDetail, title: "Show", baseUrl: phone.baseUrl,
    deviceLabel: "Phone", items: [], skipExisting: true,
  });
  expect(app.mobileTransfer.lastNote).toContain("Transferred 1 file");
  expect(app.mobileTransfer.lastError).toContain(warning);
  expect(app.mobileTransfer.lastError).toContain(failure);
  expect(toast).toHaveBeenCalledWith(expect.stringContaining("progress (\u21931 / \u21913)"), "error", 10000);
});

it("picker persists explicit device selection, blocks switching during sync, and retains choice across reopen", async () => {
  const tablet = { ...phone, baseUrl: "http://127.0.0.1:8088", deviceName: "Tablet" };
  let savedLastUrl = phone.baseUrl;
  const savedWrites: string[] = [];
  let finishStatus!: () => void;
  const pendingStatus = new Promise<void>(resolve => { finishStatus = resolve; });
  let finishSync!: () => void;
  const pendingSync = new Promise<void>(resolve => { finishSync = resolve; });
  const status = vi.fn(async (overrideUrl?: string | null) => {
    if (overrideUrl === phone.baseUrl) {
      await pendingStatus;
      return phone;
    }
    return tablet;
  });

  mockIPC(async (cmd, args) => {
    switch (cmd) {
      case "mobile_discover_all":
        return savedLastUrl === tablet.baseUrl ? [tablet, phone] : [phone, tablet];
      case "mobile_transfer_episodes":
        savedLastUrl = (args as { baseUrl: string }).baseUrl;
        return { uploadedFiles: 1, skippedFiles: 0 };
      case "mobile_status":
        return status((args as { overrideUrl?: string | null }).overrideUrl);
      case "mobile_sync_state":
        await pendingSync;
        return {
          protocolVersion: 2, pulledProgress: 0, pushedProgress: 0,
          pulledWords: 0, pushedWords: 0, linkedAnilist: false,
        };
      case "set_pref": {
        const { key, value } = args as { key: string; value: string };
        if (key === "mobile_last_url") {
          savedLastUrl = value;
          savedWrites.push(value);
        }
        return {};
      }
      default:
        return {};
    }
  }, { shouldMockEvents: true });
  vi.spyOn(app, "toast").mockImplementation(() => {});

  const target = document.body.appendChild(document.createElement("div"));
  const props = {
    detail: { anilistId: 10, episodeList: [{
      epKey: "1", number: 1, files: [{ fileName: "show.mkv", size: 10, path: "show.mkv" }], subtitles: [],
    }] } as unknown as MediaDetail,
    title: "Show", onclose: () => {},
  };
  let view = mount(Picker, { target, props });
  try {
    await vi.waitFor(() => expect(button("Tablet")).toBeDefined());
    // Passive discovery must not write pref.mobile_last_url.
    expect(savedWrites).toEqual([]);

    // Send on Phone, then switch to Tablet while Phone's post-transfer status is delayed.
    button("Send 1 Episode")!.click();
    await vi.waitFor(() => expect(status).toHaveBeenCalledWith(phone.baseUrl));
    button("Tablet")!.click();
    await vi.waitFor(() => expect(savedLastUrl).toBe(tablet.baseUrl));
    expect(savedWrites).toEqual([tablet.baseUrl]);

    // Resolving Phone's late status leaves both UI and persisted destination on Tablet.
    finishStatus();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(target.querySelector(".dev-pill.active")?.textContent).toContain("Tablet");
    expect(savedLastUrl).toBe(tablet.baseUrl);

    // Device switching is locked while state sync is in flight.
    button("Sync Progress & Words")!.click();
    await vi.waitFor(() => {
      const pills = Array.from(target.querySelectorAll<HTMLButtonElement>(".dev-pill"));
      expect(pills.length).toBe(2);
      expect(pills.every(p => p.disabled)).toBe(true);
    });
    finishSync();
    await vi.waitFor(() => {
      const pills = Array.from(target.querySelectorAll<HTMLButtonElement>(".dev-pill"));
      expect(pills.every(p => !p.disabled)).toBe(true);
    });
  } finally {
    finishStatus();
    finishSync();
    await unmount(view);
  }

  // Reopening the modal in the next session retains Tablet as the active destination.
  view = mount(Picker, { target, props });
  try {
    await vi.waitFor(() => expect(target.querySelector(".dev-pill.active")?.textContent).toContain("Tablet"));
  } finally {
    await unmount(view);
  }
});

it("settings ignores a late status after switching to a manually entered device", async () => {
  const tablet = { ...phone, baseUrl: "http://127.0.0.1:8088", deviceName: "Tablet" };
  let savedLastUrl = phone.baseUrl;
  let finishPhoneStatus!: () => void;
  const pendingPhoneStatus = new Promise<void>(resolve => { finishPhoneStatus = resolve; });
  const status = vi.fn(async () => {
    await pendingPhoneStatus;
    return { ...phone, dictionaryCount: 1 };
  });

  mockIPC(async (cmd, args) => {
    switch (cmd) {
      case "get_prefs":
        return { mobile_last_url: savedLastUrl };
      case "mobile_discover": {
        const hint = (args as { manualHint?: string | null }).manualHint;
        return hint === tablet.baseUrl ? tablet : phone;
      }
      case "mobile_transfer_dictionaries":
        return 1;
      case "mobile_status":
        return status();
      case "set_pref": {
        const { key, value } = args as { key: string; value: string };
        if (key === "mobile_last_url") savedLastUrl = value;
        return {};
      }
      default:
        return {};
    }
  }, { shouldMockEvents: true });
  vi.spyOn(app, "toast").mockImplementation(() => {});

  const target = document.body.appendChild(document.createElement("div"));
  const view = mount(Settings, { target });
  try {
    button("Find Device")!.click();
    await vi.waitFor(() => expect(target.textContent).toContain(phone.baseUrl));

    button("Send Yomitan Dicts")!.click();
    await vi.waitFor(() => expect(status).toHaveBeenCalled());

    const input = target.querySelector<HTMLInputElement>("#mobile-url-hint")!;
    input.value = tablet.baseUrl;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    button("Find Device")!.click();
    await vi.waitFor(() => expect(target.textContent).toContain("Tablet"));
    expect(savedLastUrl).toBe(tablet.baseUrl);

    finishPhoneStatus();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(target.textContent).toContain("Tablet");
    expect(target.textContent).not.toContain(phone.baseUrl);
    expect(savedLastUrl).toBe(tablet.baseUrl);
  } finally {
    finishPhoneStatus();
    await unmount(view);
  }
});
