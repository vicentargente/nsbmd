use crate::{
    data_structures::{name::Name, name_list::NameList},
    debug_info::DebugInfo,
    error::AppError,
    subfiles::pat::pattern_animation::PatternAnimation,
    util::number::alignment::get_4_byte_alignment,
};

pub mod pattern_animation;

#[derive(Debug, Clone)]
pub struct Pat {
    stamp: [u8; 4],
    filesize: u32,
    pattern_animations: NameList<u32>,

    // Actual data
    pattern_animations_data: Vec<PatternAnimation>,

    // Debug info
    _debug_info: DebugInfo,
}

impl Pat {
    pub fn from_bytes(bytes: &[u8], debug_info: DebugInfo) -> Result<Pat, AppError> {
        if bytes.len() < 8 {
            return Err(AppError::new("PAT needs at least 8 bytes to start reading"));
        }

        let stamp = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if &stamp != b"PAT0" {
            return Err(AppError::new("Invalid stamp for PAT (expected PAT0)"));
        }

        let filesize = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);

        if bytes.len() < filesize as usize {
            return Err(AppError::new(&format!("PAT needs at least {} bytes", filesize)));
        }

        let bytes = &bytes[..filesize as usize];
        let pattern_animations = NameList::<u32>::from_bytes(&bytes[8..])?;

        // Actual data
        let mut pattern_animations_data = Vec::with_capacity(pattern_animations.len());
        if pattern_animations.len() > 0 {
            let last_animation_offset = pattern_animations
                .get_data_last()
                .copied()
                .ok_or_else(|| {
                    AppError::new(
                        "UNREACHABLE: Trying to extract last pattern animation from empty list",
                    )
                })?;

            let last_interval = (last_animation_offset, filesize);

            for (animation_offset, animation_end) in pattern_animations
                .data_windows(2)
                .map(|w| (w[0], w[1]))
                .chain([last_interval])
            {
                if animation_offset > animation_end || animation_end as usize > bytes.len() {
                    return Err(AppError::new(&format!(
                        "Invalid PatternAnimation slice bounds: {}..{} (filesize: {})",
                        animation_offset,
                        animation_end,
                        bytes.len()
                    )));
                }

                let anim_slice = &bytes[animation_offset as usize..animation_end as usize];
                let animation_data = PatternAnimation::from_bytes_exact(
                    anim_slice,
                    debug_info.derive_new_from_offset(animation_offset),
                )?;
                pattern_animations_data.push(animation_data);
            }
        }

        Ok(Pat {
            stamp,
            filesize,
            pattern_animations,
            pattern_animations_data,
            _debug_info: debug_info,
        })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new("Buffer is too small to write PAT"));
        }

        buffer[0..4].copy_from_slice(&self.stamp);
        buffer[4..8].copy_from_slice(&self.filesize.to_le_bytes());
        self.pattern_animations.write_bytes(&mut buffer[8..])?;

        for (i, &offset) in self.pattern_animations.data_iter().enumerate() {
            let offset = offset as usize;
            let animation = &self.pattern_animations_data[i];
            animation.write_bytes(&mut buffer[offset..])?;
        }

        Ok(())
    }

    pub fn rebase(&mut self) {
        if self.pattern_animations.len() != self.pattern_animations_data.len() {
            panic!(
                "Unexpected mismatch between pattern_animations header and pattern_animations data"
            );
        }

        self.pattern_animations.rebase();

        let mut prev_offset = (8 + self.pattern_animations.size()) as u32;
        let mut prev_size = 0u32;

        let iter = self
            .pattern_animations
            .data_iter_mut()
            .zip(self.pattern_animations_data.iter_mut());
        for (offset, animation) in iter {
            animation.rebase();

            let new_offset = get_4_byte_alignment((prev_offset + prev_size) as usize) as u32;
            *offset = new_offset;

            prev_offset = new_offset;
            prev_size = animation.size() as u32;
        }

        self.filesize = prev_offset + prev_size;
    }

    pub fn size(&self) -> usize {
        self.filesize as usize
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut bytes = vec![0u8; self.filesize as usize];
        self.write_bytes(&mut bytes)?;
        Ok(bytes)
    }

    pub fn len(&self) -> usize {
        self.pattern_animations_data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pattern_animations_data.is_empty()
    }

    pub fn get_pattern_animation(&self, index: usize) -> Option<&PatternAnimation> {
        self.pattern_animations_data.get(index)
    }

    pub fn get_pattern_animation_mut(&mut self, index: usize) -> Option<&mut PatternAnimation> {
        self.pattern_animations_data.get_mut(index)
    }

    pub fn get_pattern_animation_name(&self, index: usize) -> Option<&Name> {
        self.pattern_animations.get_name(index)
    }

    pub fn get_pattern_animation_name_mut(&mut self, index: usize) -> Option<&mut Name> {
        self.pattern_animations.get_name_mut(index)
    }

    pub fn pattern_animation_iter(&self) -> impl Iterator<Item = &PatternAnimation> {
        self.pattern_animations_data.iter()
    }

    pub fn pattern_animation_iter_mut(&mut self) -> impl Iterator<Item = &mut PatternAnimation> {
        self.pattern_animations_data.iter_mut()
    }

    pub fn pattern_animation_names_iter(&self) -> impl Iterator<Item = &Name> {
        self.pattern_animations.names_iter()
    }

    pub fn pattern_animation_names_iter_mut(&mut self) -> impl Iterator<Item = &mut Name> {
        self.pattern_animations.names_iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        container::Container,
        subfiles::pat::pattern_animation::{keyframe::Keyframe, track::Track},
        traits::BinarySerializable,
    };

    fn make_name_bytes(s: &str) -> [u8; 16] {
        let mut buf = [0u8; 16];
        let b = s.as_bytes();
        buf[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        buf
    }

    /// Helper to build a valid binary `NameList<T>` matching Nitro System layout.
    fn build_name_list_bytes<T: BinarySerializable>(entries: &[(&str, T)], elem_size: u16) -> Vec<u8> {
        let count = entries.len() as u8;
        let unknown_size: u16 = 4 + 8 + (count as u16) * 4;
        let data_section_size: u16 = 4 + (count as u16) * elem_size + (count as u16) * 16;
        let total_size: u16 = unknown_size + data_section_size;

        let mut buf = Vec::with_capacity(total_size as usize);
        buf.push(0); // dummy
        buf.push(count); // count
        buf.extend_from_slice(&total_size.to_le_bytes()); // size

        // UnknownHeader
        buf.extend_from_slice(&8u16.to_le_bytes()); // subheader_size
        buf.extend_from_slice(&unknown_size.to_le_bytes()); // unknown_size (offset to element_size)
        buf.extend_from_slice(&0x0000_007Fu32.to_le_bytes()); // unknown root node

        // Unknown entries (Pat tree nodes)
        for i in 0..count {
            buf.extend_from_slice(&(i as u32).to_le_bytes());
        }

        // Data section header
        buf.extend_from_slice(&elem_size.to_le_bytes());
        buf.extend_from_slice(&data_section_size.to_le_bytes());

        // Data entries
        for (_, item) in entries {
            buf.extend_from_slice(&item.to_bytes().unwrap());
        }

        // Names
        for (name, _) in entries {
            buf.extend_from_slice(&make_name_bytes(name));
        }

        assert_eq!(buf.len(), total_size as usize);
        buf
    }

    fn build_pattern_animation_bytes(
        num_frames: u16,
        tracks: &[(&str, u16, u16, &[Keyframe])], // (name, flag, unknown, keyframes)
        tex_names: &[&str],
        pal_names: &[&str],
    ) -> Vec<u8> {
        let tracks_list_size = 4 + 8 + tracks.len() * 4 + 4 + tracks.len() * Track::SIZE + tracks.len() * Name::SIZE;
        let mut cur_off = 12 + tracks_list_size;

        let mut track_entries = Vec::with_capacity(tracks.len());
        for &(name, flag, unknown, kfs) in tracks {
            track_entries.push((
                name,
                Track::new(kfs.len() as u16, flag, unknown, cur_off as u16),
            ));
            cur_off += kfs.len() * Keyframe::SIZE;
        }

        let texture_names_off = cur_off as u16;
        cur_off += tex_names.len() * Name::SIZE;

        let palette_names_off = cur_off as u16;
        cur_off += pal_names.len() * Name::SIZE;

        let mut buf = Vec::with_capacity(cur_off);
        buf.extend_from_slice(b"M\0PT"); // unknown / header
        buf.extend_from_slice(&num_frames.to_le_bytes());
        buf.push(tex_names.len() as u8);
        buf.push(pal_names.len() as u8);
        buf.extend_from_slice(&texture_names_off.to_le_bytes());
        buf.extend_from_slice(&palette_names_off.to_le_bytes());

        let tracks_bytes = build_name_list_bytes(&track_entries, Track::SIZE as u16);
        assert_eq!(tracks_bytes.len(), tracks_list_size);
        buf.extend_from_slice(&tracks_bytes);

        for &(_, _, _, kfs) in tracks {
            for kf in kfs {
                buf.extend_from_slice(&kf.to_bytes().unwrap());
            }
        }

        for &name in tex_names {
            buf.extend_from_slice(&make_name_bytes(name));
        }

        for &name in pal_names {
            buf.extend_from_slice(&make_name_bytes(name));
        }

        assert_eq!(buf.len(), cur_off);
        buf
    }

    fn build_pat_bytes(anims: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let list_size = 4 + 8 + anims.len() * 4 + 4 + anims.len() * 4 + anims.len() * Name::SIZE;
        let mut cur_off = 8 + list_size;

        let mut entries: Vec<(&str, u32)> = Vec::with_capacity(anims.len());
        for (name, data) in anims {
            entries.push((name, cur_off as u32));
            cur_off += data.len();
        }

        let filesize = cur_off as u32;
        let mut buf = Vec::with_capacity(filesize as usize);
        buf.extend_from_slice(b"PAT0");
        buf.extend_from_slice(&filesize.to_le_bytes());
        buf.extend_from_slice(&build_name_list_bytes(&entries, 4));
        for (_, data) in anims {
            buf.extend_from_slice(data);
        }

        assert_eq!(buf.len(), filesize as usize);
        buf
    }

    fn build_nsbtp_container_bytes(pat_bytes: &[u8]) -> Vec<u8> {
        let subfile_offset: u32 = 0x10 + 4;
        let filesize = subfile_offset + pat_bytes.len() as u32;

        let mut buf = Vec::with_capacity(filesize as usize);
        buf.extend_from_slice(b"BTP0"); // stamp
        buf.extend_from_slice(&0xFEFFu16.to_le_bytes()); // bom
        buf.extend_from_slice(&0x0001u16.to_le_bytes()); // version
        buf.extend_from_slice(&filesize.to_le_bytes()); // filesize
        buf.extend_from_slice(&16u16.to_le_bytes()); // header_size
        buf.extend_from_slice(&1u16.to_le_bytes()); // num_subfiles
        buf.extend_from_slice(&subfile_offset.to_le_bytes()); // subfile offset 0
        buf.extend_from_slice(pat_bytes);
        buf
    }

    #[test]
    fn test_pat_roundtrip_exact_and_rebase() {
        let anim0 = build_pattern_animation_bytes(
            60,
            &[
                (
                    "eye_mat",
                    0,
                    0x0100,
                    &[
                        Keyframe::new(0, 0, 0),
                        Keyframe::new(20, 1, 0),
                        Keyframe::new(40, 2, 1),
                    ],
                ),
                (
                    "mouth_mat",
                    1, // non-zero flag (e.g. NOPLTT)
                    0x0080,
                    &[Keyframe::new(0, 0, 0), Keyframe::new(30, 1, 0)],
                ),
            ],
            &["tex_open", "tex_half", "tex_closed"],
            &["pal_day", "pal_night"],
        );

        let anim1 = build_pattern_animation_bytes(
            10,
            &[("body_mat", 0, 0x0100, &[Keyframe::new(0, 0, 0)])],
            &["body_tex"],
            &[], // 0 palette names
        );

        let pat_bytes = build_pat_bytes(&[("blink", anim0), ("idle", anim1)]);
        let container_bytes = build_nsbtp_container_bytes(&pat_bytes);

        let mut container =
            Container::from_bytes(&container_bytes).expect("Failed to parse NSBTP container");

        // 1. Exact byte match without rebase
        let serialized_direct = container.to_bytes().expect("Failed to serialize container");
        assert_eq!(serialized_direct, container_bytes);

        // 2. Verify parsed structure
        let pat = container.get_pat(0).expect("Missing PAT subfile");
        assert_eq!(pat.len(), 2);
        assert_eq!(
            pat.get_pattern_animation_name(0)
                .unwrap()
                .to_not_null_string()
                .unwrap(),
            "blink"
        );
        assert_eq!(
            pat.get_pattern_animation_name(1)
                .unwrap()
                .to_not_null_string()
                .unwrap(),
            "idle"
        );

        let blink = pat.get_pattern_animation(0).unwrap();
        assert_eq!(blink.num_frames(), 60);
        assert_eq!(blink.num_tracks(), 2);
        assert_eq!(blink.get_track(1).unwrap().flag(), 1);
        assert_eq!(blink.get_track_keyframes(0).unwrap().len(), 3);
        assert_eq!(blink.get_track_keyframes(1).unwrap().len(), 2);
        assert_eq!(blink.texture_names().len(), 3);
        assert_eq!(blink.palette_names().len(), 2);

        let idle = pat.get_pattern_animation(1).unwrap();
        assert_eq!(idle.num_palette_names(), 0);
        assert!(idle.palette_names().is_empty());

        // 3. Exact byte match AFTER rebase
        container.rebase();
        let serialized_rebased = container
            .to_bytes()
            .expect("Failed to serialize rebased container");
        assert_eq!(serialized_rebased, container_bytes);
    }

    #[test]
    fn test_pat_size_changing_modifications_and_rebase() {
        let anim0 = build_pattern_animation_bytes(
            30,
            &[
                ("mat_a", 0, 0x0100, &[Keyframe::new(0, 0, 0)]),
                ("mat_b", 0, 0x0100, &[Keyframe::new(0, 0, 0)]),
            ],
            &["tex_0"],
            &["pal_0"],
        );
        let anim1 = build_pattern_animation_bytes(
            15,
            &[("mat_c", 0, 0x0100, &[Keyframe::new(0, 0, 0)])],
            &["tex_c"],
            &["pal_c"],
        );

        let pat_bytes = build_pat_bytes(&[("anim0", anim0), ("anim1", anim1)]);
        let container_bytes = build_nsbtp_container_bytes(&pat_bytes);
        let original_size = container_bytes.len();

        let mut container = Container::from_bytes(&container_bytes).unwrap();
        {
            let pat = container.get_pat_mut(0).unwrap();
            let anim = pat.get_pattern_animation_mut(0).unwrap();
            // Add 2 keyframes (+8 bytes), 1 texture name (+16 bytes), 1 palette name (+16 bytes)
            anim.get_track_keyframes_mut(0)
                .unwrap()
                .push(Keyframe::new(10, 1, 0));
            anim.get_track_keyframes_mut(0)
                .unwrap()
                .push(Keyframe::new(20, 1, 1));
            anim.texture_names_mut()
                .push(Name::from_bytes(&make_name_bytes("tex_1")).unwrap());
            anim.palette_names_mut()
                .push(Name::from_bytes(&make_name_bytes("pal_1")).unwrap());
        }

        container.rebase();
        let modified_bytes = container.to_bytes().unwrap();
        assert_eq!(modified_bytes.len(), original_size + 8 + 16 + 16);

        // Re-parse modified container and verify everything survived cleanly
        let mut reparsed = Container::from_bytes(&modified_bytes).unwrap();
        let pat = reparsed.get_pat(0).unwrap();
        let anim0_reparsed = pat.get_pattern_animation(0).unwrap();
        assert_eq!(anim0_reparsed.get_track(0).unwrap().num_keyframes(), 3);
        assert_eq!(anim0_reparsed.get_track_keyframes(0).unwrap().len(), 3);
        assert_eq!(
            anim0_reparsed.get_track_keyframes(0).unwrap()[2],
            Keyframe::new(20, 1, 1)
        );
        assert_eq!(anim0_reparsed.num_texture_names(), 2);
        assert_eq!(
            anim0_reparsed.texture_names()[1]
                .to_not_null_string()
                .unwrap(),
            "tex_1"
        );
        assert_eq!(anim0_reparsed.num_palette_names(), 2);
        assert_eq!(
            anim0_reparsed.palette_names()[1]
                .to_not_null_string()
                .unwrap(),
            "pal_1"
        );

        // Second animation must still be intact at its shifted offset
        let anim1_reparsed = pat.get_pattern_animation(1).unwrap();
        assert_eq!(anim1_reparsed.num_frames(), 15);
        assert_eq!(
            anim1_reparsed.texture_names()[0]
                .to_not_null_string()
                .unwrap(),
            "tex_c"
        );

        // Rebase + serialize again must be idempotent
        reparsed.rebase();
        assert_eq!(reparsed.to_bytes().unwrap(), modified_bytes);
    }

    #[test]
    fn test_pat_evaluate_track() {
        let anim_bytes = build_pattern_animation_bytes(
            60,
            &[(
                "eye",
                0,
                0,
                &[
                    Keyframe::new(5, 0, 0),
                    Keyframe::new(20, 1, 0),
                    Keyframe::new(40, 2, 1),
                ],
            )],
            &["t0", "t1", "t2"],
            &["p0", "p1"],
        );
        let anim = PatternAnimation::from_bytes_exact(&anim_bytes, DebugInfo { offset: 0 }).unwrap();

        // Before first keyframe
        assert!(anim.evaluate_track(0, 0).is_none());
        assert!(anim.evaluate_track(0, 4).is_none());

        // At and between keyframes
        let (t, p) = anim.evaluate_track(0, 5).unwrap();
        assert_eq!(t.unwrap().to_not_null_string().unwrap(), "t0");
        assert_eq!(p.unwrap().to_not_null_string().unwrap(), "p0");

        let (t, p) = anim.evaluate_track(0, 19).unwrap();
        assert_eq!(t.unwrap().to_not_null_string().unwrap(), "t0");
        assert_eq!(p.unwrap().to_not_null_string().unwrap(), "p0");

        let (t, p) = anim.evaluate_track(0, 20).unwrap();
        assert_eq!(t.unwrap().to_not_null_string().unwrap(), "t1");
        assert_eq!(p.unwrap().to_not_null_string().unwrap(), "p0");

        let (t, p) = anim.evaluate_track(0, 59).unwrap();
        assert_eq!(t.unwrap().to_not_null_string().unwrap(), "t2");
        assert_eq!(p.unwrap().to_not_null_string().unwrap(), "p1");
    }

    #[test]
    fn test_pat_invalid_inputs() {
        assert!(Pat::from_bytes(&[0u8; 4], DebugInfo { offset: 0 }).is_err());
        assert!(Pat::from_bytes(b"JNT0\x08\x00\x00\x00", DebugInfo { offset: 0 }).is_err());
        assert!(Pat::from_bytes(b"PAT0\xFF\x00\x00\x00", DebugInfo { offset: 0 }).is_err());
    }
}
