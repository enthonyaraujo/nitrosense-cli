use winapi::um::sysinfoapi::GetSystemFirmwareTable;

// Keep raw SMBIOS data local. Only expose a match for the APGe 0x884xx
// single-zone keyboard layout, never serial numbers or firmware strings.
pub(super) fn keyboard_match() -> bool {
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if !(8..=16 * 1024 * 1024).contains(&size) {
        return false;
    }
    let mut raw = vec![0u8; size as usize];
    let read = unsafe { GetSystemFirmwareTable(RSMB, 0, raw.as_mut_ptr().cast(), size) };
    read == size && raw[4..8] == (size - 8).to_le_bytes() && matches_layout(&raw[8..]) == Some(true)
}

fn matches_layout(mut data: &[u8]) -> Option<bool> {
    let (mut hotkey, mut zones) = (None, None);
    while !data.is_empty() {
        let len = usize::from(*data.get(1)?);
        if len < 4 {
            return None;
        }
        let record = data.get(..len)?;
        let strings = &data[len..];
        let end = strings.windows(2).position(|pair| pair == [0, 0])?;
        data = &strings[end + 2..];
        match record[0] {
            // Acer OEM hotkeys: key, type, little-endian function.
            170 => {
                let (keys, remainder) = record.get(14..)?.as_chunks::<4>();
                if hotkey.is_some() || !remainder.is_empty() {
                    return None;
                }
                let mut lighting = keys
                    .iter()
                    .filter(|k| (0x81..=0x9f).contains(&k[0]) && k[2..] == [8, 0]);
                hotkey = Some(*lighting.next()? == [0x84, 2, 8, 0] && lighting.next().is_none());
            }
            // Acer OEM features: feature 8 is KeyBoardArea.
            172 => {
                let (features, remainder) = record.get(6..)?.as_chunks::<3>();
                if zones.is_some() || !remainder.is_empty() {
                    return None;
                }
                let mut areas = features.iter().filter(|f| f[0] == 8);
                zones = Some(*areas.next()? == [8, 1, 0] && areas.next().is_none());
            }
            127 => break,
            _ => {}
        }
    }
    Some(hotkey? && zones?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_unambiguous_single_zone_and_matching_hotkey() {
        let keys = [
            170, 18, 0, 0, 1, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0x84, 2, 8, 0, 0, 0,
        ];
        let zones = [172, 9, 0, 0, 2, 0, 8, 1, 0, 0, 0];
        let table = [&[1, 4, 0, 0, 65, 0, 0][..], &keys, &zones].concat();
        assert_eq!(matches_layout(&table), Some(true));
        for len in 0..table.len() {
            assert_ne!(matches_layout(&table[..len]), Some(true));
        }
        for i in [1, 8, 21, 23, 28, 33, 34] {
            let mut bad = table.clone();
            bad[i] = 0;
            assert_ne!(matches_layout(&bad), Some(true));
        }
        for duplicate in [&keys[..], &zones[..]] {
            assert_ne!(
                matches_layout(&[&table[..], duplicate].concat()),
                Some(true)
            );
        }
    }
}
