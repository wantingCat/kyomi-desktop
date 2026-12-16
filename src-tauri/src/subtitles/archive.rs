use super::*;

// ---------------------------------------------------------------------------
// Shared Bounds-Checked Pure-Rust ZIP Central Directory Reader (`H-06`)
// ---------------------------------------------------------------------------

pub(crate) struct ZipCentralEntry<'a> {
    pub name: String,
    pub method: u16,
    pub uncomp_size: usize,
    pub comp_slice: &'a [u8],
}

impl<'a> ZipCentralEntry<'a> {
    pub fn decompress(&self, max_bytes: u64) -> Result<Vec<u8>> {
        match self.method {
            0 => {
                if (self.comp_slice.len() as u64) > max_bytes {
                    bail!(
                        "ZIP entry '{}' exceeds maximum allowed size ({max_bytes} bytes)",
                        self.name
                    );
                }
                Ok(self.comp_slice.to_vec())
            }
            8 => {
                let cap = self.uncomp_size.min(max_bytes as usize).min(8 * 1024 * 1024);
                let mut buf = Vec::with_capacity(cap);
                let mut limited =
                    DeflateDecoder::new(self.comp_slice).take(max_bytes.saturating_add(1));
                limited.read_to_end(&mut buf)?;
                if (buf.len() as u64) > max_bytes {
                    bail!(
                        "ZIP entry '{}' decompressed size exceeds limit ({max_bytes} bytes)",
                        self.name
                    );
                }
                Ok(buf)
            }
            other => bail!(
                "Unsupported ZIP compression method {other} for '{}'",
                self.name
            ),
        }
    }
}

pub(crate) fn iter_zip_entries(zip_bytes: &[u8]) -> Result<Vec<ZipCentralEntry<'_>>> {
    if zip_bytes.len() < 22 {
        bail!("ZIP archive is too small");
    }
    let min_pos = zip_bytes.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for i in (min_pos..=zip_bytes.len() - 22).rev() {
        if &zip_bytes[i..i + 4] == b"PK\x05\x06" {
            let comment_len = u16::from_le_bytes([zip_bytes[i + 20], zip_bytes[i + 21]]) as usize;
            if i.checked_add(22).and_then(|p| p.checked_add(comment_len)) <= Some(zip_bytes.len()) {
                eocd_pos = Some(i);
                break;
            }
        }
    }
    let eocd = eocd_pos.ok_or_else(|| anyhow!("Invalid ZIP archive (EOCD not found)"))?;
    let total_entries = u16::from_le_bytes([zip_bytes[eocd + 10], zip_bytes[eocd + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        zip_bytes[eocd + 16],
        zip_bytes[eocd + 17],
        zip_bytes[eocd + 18],
        zip_bytes[eocd + 19],
    ]) as usize;
    if cd_offset > eocd {
        bail!("Invalid ZIP central directory offset");
    }

    let max_possible = (eocd - cd_offset) / 46;
    let mut entries = Vec::with_capacity(total_entries.min(max_possible).min(16_384));
    let mut pos = cd_offset;

    for _ in 0..total_entries {
        let Some(hdr_end) = pos.checked_add(46) else {
            break;
        };
        if hdr_end > zip_bytes.len() || &zip_bytes[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            zip_bytes[pos + 20],
            zip_bytes[pos + 21],
            zip_bytes[pos + 22],
            zip_bytes[pos + 23],
        ]) as usize;
        let uncomp_size = u32::from_le_bytes([
            zip_bytes[pos + 24],
            zip_bytes[pos + 25],
            zip_bytes[pos + 26],
            zip_bytes[pos + 27],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([zip_bytes[pos + 30], zip_bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([zip_bytes[pos + 32], zip_bytes[pos + 33]]) as usize;
        let lfh_offset = u32::from_le_bytes([
            zip_bytes[pos + 42],
            zip_bytes[pos + 43],
            zip_bytes[pos + 44],
            zip_bytes[pos + 45],
        ]) as usize;

        let Some(name_end) = hdr_end.checked_add(name_len) else {
            bail!("Overflow in ZIP central directory entry name");
        };
        let Some(next_pos) = name_end
            .checked_add(extra_len)
            .and_then(|p| p.checked_add(comment_len))
        else {
            bail!("Overflow in ZIP central directory entry");
        };
        if name_end > zip_bytes.len() || next_pos > zip_bytes.len() {
            bail!("Truncated ZIP central directory entry");
        }

        let name = String::from_utf8_lossy(&zip_bytes[hdr_end..name_end]).into_owned();
        pos = next_pos;

        let Some(lfh_end) = lfh_offset.checked_add(30) else {
            continue;
        };
        if lfh_end > zip_bytes.len() || &zip_bytes[lfh_offset..lfh_offset + 4] != b"PK\x03\x04" {
            continue;
        }
        let lfh_name_len =
            u16::from_le_bytes([zip_bytes[lfh_offset + 26], zip_bytes[lfh_offset + 27]]) as usize;
        let lfh_extra_len =
            u16::from_le_bytes([zip_bytes[lfh_offset + 28], zip_bytes[lfh_offset + 29]]) as usize;
        let Some(data_start) = lfh_end
            .checked_add(lfh_name_len)
            .and_then(|p| p.checked_add(lfh_extra_len))
        else {
            continue;
        };
        let Some(data_end) = data_start.checked_add(comp_size) else {
            continue;
        };
        if data_end > zip_bytes.len() {
            continue;
        }

        entries.push(ZipCentralEntry {
            name,
            method,
            uncomp_size,
            comp_slice: &zip_bytes[data_start..data_end],
        });
    }

    Ok(entries)
}
