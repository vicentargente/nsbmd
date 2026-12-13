use crate::{
    data_structures::{name::Name, name_list::NameList},
    debug_info::DebugInfo,
    error::AppError,
    subfiles::srt::material_animation::MaterialAnimation,
    util::number::alignment::get_4_byte_alignment,
};

pub mod material_animation;

#[derive(Debug, Clone)]
pub struct Srt {
    stamp: [u8; 4],
    filesize: u32,
    material_animations: NameList<u32>,

    // Actual data
    material_animations_data: Vec<MaterialAnimation>,

    // Debug info
    _debug_info: DebugInfo,
}

impl Srt {
    pub fn from_bytes(bytes: &[u8], debug_info: DebugInfo) -> Result<Srt, AppError> {
        if bytes.len() < 8 {
            return Err(AppError::new("SRT needs at least 8 bytes to start reading"));
        }

        let stamp = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if &stamp != b"SRT0" {
            return Err(AppError::new("Invalid stamp for SRT (expected SRT0)"));
        }

        let filesize = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);

        if bytes.len() < filesize as usize {
            return Err(AppError::new(&format!("SRT needs at least {} bytes", filesize)));
        }

        let bytes = &bytes[..filesize as usize];
        let material_animations = NameList::<u32>::from_bytes(&bytes[8..])?;

        // Actual data
        let mut material_animations_data = Vec::with_capacity(material_animations.len());
        if material_animations.len() > 0 {
            let last_animation_offset = material_animations
                .get_data_last()
                .copied()
                .ok_or_else(|| {
                    AppError::new(
                        "UNREACHABLE: Trying to extract last material animation from empty list",
                    )
                })?;

            let last_interval = (last_animation_offset, filesize);

            for (animation_offset, animation_end) in material_animations
                .data_windows(2)
                .map(|w| (w[0], w[1]))
                .chain([last_interval])
            {
                if animation_offset > animation_end || animation_end as usize > bytes.len() {
                    return Err(AppError::new(&format!(
                        "Invalid MaterialAnimation slice bounds: {}..{} (filesize: {})",
                        animation_offset,
                        animation_end,
                        bytes.len()
                    )));
                }

                let anim_slice = &bytes[animation_offset as usize..animation_end as usize];
                let animation_data = MaterialAnimation::from_bytes_exact(
                    anim_slice,
                    debug_info.derive_new_from_offset(animation_offset),
                )?;
                material_animations_data.push(animation_data);
            }
        }

        Ok(Srt {
            stamp,
            filesize,
            material_animations,
            material_animations_data,
            _debug_info: debug_info,
        })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new("Buffer is too small to write SRT"));
        }

        buffer[0..4].copy_from_slice(&self.stamp);
        buffer[4..8].copy_from_slice(&self.filesize.to_le_bytes());
        self.material_animations.write_bytes(&mut buffer[8..])?;

        for (i, &offset) in self.material_animations.data_iter().enumerate() {
            let offset = offset as usize;
            let animation = &self.material_animations_data[i];
            animation.write_bytes(&mut buffer[offset..])?;
        }

        Ok(())
    }

    pub fn rebase(&mut self) {
        if self.material_animations.len() != self.material_animations_data.len() {
            panic!(
                "Unexpected mismatch between material_animations header and material_animations data"
            );
        }

        self.material_animations.rebase();

        let mut prev_offset = (8 + self.material_animations.size()) as u32;
        let mut prev_size = 0u32;

        let iter = self
            .material_animations
            .data_iter_mut()
            .zip(self.material_animations_data.iter_mut());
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
        self.material_animations_data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.material_animations_data.is_empty()
    }

    pub fn get_material_animation(&self, index: usize) -> Option<&MaterialAnimation> {
        self.material_animations_data.get(index)
    }

    pub fn get_material_animation_mut(&mut self, index: usize) -> Option<&mut MaterialAnimation> {
        self.material_animations_data.get_mut(index)
    }

    pub fn get_material_animation_name(&self, index: usize) -> Option<&Name> {
        self.material_animations.get_name(index)
    }

    pub fn get_material_animation_name_mut(&mut self, index: usize) -> Option<&mut Name> {
        self.material_animations.get_name_mut(index)
    }

    pub fn material_animation_iter(&self) -> impl Iterator<Item = &MaterialAnimation> {
        self.material_animations_data.iter()
    }

    pub fn material_animation_iter_mut(&mut self) -> impl Iterator<Item = &mut MaterialAnimation> {
        self.material_animations_data.iter_mut()
    }

    pub fn material_animation_names_iter(&self) -> impl Iterator<Item = &Name> {
        self.material_animations.names_iter()
    }

    pub fn material_animation_names_iter_mut(&mut self) -> impl Iterator<Item = &mut Name> {
        self.material_animations.names_iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        container::Container,
        subfiles::srt::material_animation::{
            TexMtxMode,
            channel::{ChannelInfo, RotationChannel, RotationSample, ScalarChannel},
            track::{MaterialTrack, TrackDescriptor},
        },
        traits::BinarySerializable,
        util::number::fixed_point::{fixed_1_19_12::Fixed1_19_12, fixed_1_3_12::Fixed1_3_12},
    };

    fn make_name_bytes(s: &str) -> [u8; 16] {
        let mut buf = [0u8; 16];
        let b = s.as_bytes();
        buf[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        buf
    }

    fn build_name_list_bytes<T: BinarySerializable>(entries: &[(&str, T)], elem_size: u16) -> Vec<u8> {
        let count = entries.len() as u8;
        let unknown_size: u16 = 4 + 8 + (count as u16) * 4;
        let data_section_size: u16 = 4 + (count as u16) * elem_size + (count as u16) * 16;
        let total_size: u16 = unknown_size + data_section_size;

        let mut buf = Vec::with_capacity(total_size as usize);
        buf.push(0);
        buf.push(count);
        buf.extend_from_slice(&total_size.to_le_bytes());

        // UnknownHeader
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.extend_from_slice(&unknown_size.to_le_bytes());
        buf.extend_from_slice(&0x0000_007Fu32.to_le_bytes());

        for i in 0..count {
            buf.extend_from_slice(&(i as u32).to_le_bytes());
        }

        buf.extend_from_slice(&elem_size.to_le_bytes());
        buf.extend_from_slice(&data_section_size.to_le_bytes());

        for (_, item) in entries {
            buf.extend_from_slice(&item.to_bytes().unwrap());
        }

        for (name, _) in entries {
            buf.extend_from_slice(&make_name_bytes(name));
        }

        assert_eq!(buf.len(), total_size as usize);
        buf
    }

    fn build_material_animation_bytes(
        num_frames: u16,
        flag: u8,
        tex_mtx_mode: u8,
        tracks: &[(&str, MaterialTrack)],
    ) -> Vec<u8> {
        let list_size = 4 + 8 + tracks.len() * 4 + 4 + tracks.len() * TrackDescriptor::SIZE + tracks.len() * Name::SIZE;
        let mut cur_off = 8 + list_size;

        let mut descriptors = Vec::with_capacity(tracks.len());
        let mut payloads: Vec<(usize, Vec<u8>)> = Vec::new();

        fn push_scalar(
            ch: &ScalarChannel,
            cur_off: &mut usize,
            payloads: &mut Vec<(usize, Vec<u8>)>,
        ) -> crate::subfiles::srt::material_animation::channel::ChannelDescriptor {
            if ch.is_const() {
                ch.to_descriptor(0)
            } else {
                *cur_off = get_4_byte_alignment(*cur_off);
                let off = *cur_off;
                let size = ch.payload_size();
                let mut p = vec![0u8; size];
                ch.write_payload(&mut p, 0).unwrap();
                payloads.push((off, p));
                *cur_off += size;
                ch.to_descriptor(off as u32)
            }
        }

        for (name, track) in tracks {
            let scale_s = push_scalar(&track.scale_s, &mut cur_off, &mut payloads);
            let scale_t = push_scalar(&track.scale_t, &mut cur_off, &mut payloads);
            let rotation = if track.rotation.is_const() {
                track.rotation.to_descriptor(0)
            } else {
                cur_off = get_4_byte_alignment(cur_off);
                let off = cur_off;
                let size = track.rotation.payload_size();
                let mut p = vec![0u8; size];
                track.rotation.write_payload(&mut p, 0).unwrap();
                payloads.push((off, p));
                cur_off += size;
                track.rotation.to_descriptor(off as u32)
            };
            let translation_s = push_scalar(&track.translation_s, &mut cur_off, &mut payloads);
            let translation_t = push_scalar(&track.translation_t, &mut cur_off, &mut payloads);

            descriptors.push((
                *name,
                TrackDescriptor {
                    scale_s,
                    scale_t,
                    rotation,
                    translation_s,
                    translation_t,
                },
            ));
        }

        let total_size = get_4_byte_alignment(cur_off);
        let mut buf = vec![0u8; total_size];
        buf[0..4].copy_from_slice(b"M\0AT");
        buf[4..6].copy_from_slice(&num_frames.to_le_bytes());
        buf[6] = flag;
        buf[7] = tex_mtx_mode;

        let list_bytes = build_name_list_bytes(&descriptors, TrackDescriptor::SIZE as u16);
        assert_eq!(list_bytes.len(), list_size);
        buf[8..8 + list_size].copy_from_slice(&list_bytes);

        for (off, data) in payloads {
            buf[off..off + data.len()].copy_from_slice(&data);
        }

        buf
    }

    fn build_srt_bytes(anims: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let list_size = 4 + 8 + anims.len() * 4 + 4 + anims.len() * 4 + anims.len() * Name::SIZE;
        let mut cur_off = 8 + list_size;

        let mut entries: Vec<(&str, u32)> = Vec::with_capacity(anims.len());
        for (name, data) in anims {
            cur_off = get_4_byte_alignment(cur_off);
            entries.push((name, cur_off as u32));
            cur_off += data.len();
        }

        let filesize = cur_off as u32;
        let mut buf = vec![0u8; filesize as usize];
        buf[0..4].copy_from_slice(b"SRT0");
        buf[4..8].copy_from_slice(&filesize.to_le_bytes());
        let list_bytes = build_name_list_bytes(&entries, 4);
        buf[8..8 + list_size].copy_from_slice(&list_bytes);

        for ((_, off), (_, data)) in entries.iter().zip(anims.iter()) {
            let start = *off as usize;
            buf[start..start + data.len()].copy_from_slice(data);
        }

        buf
    }

    fn build_nsbta_container_bytes(srt_bytes: &[u8]) -> Vec<u8> {
        let subfile_offset: u32 = 0x10 + 4;
        let filesize = subfile_offset + srt_bytes.len() as u32;

        let mut buf = Vec::with_capacity(filesize as usize);
        buf.extend_from_slice(b"BTA0");
        buf.extend_from_slice(&0xFEFFu16.to_le_bytes());
        buf.extend_from_slice(&0x0001u16.to_le_bytes());
        buf.extend_from_slice(&filesize.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&subfile_offset.to_le_bytes());
        buf.extend_from_slice(srt_bytes);
        buf
    }

    #[test]
    fn test_channel_info_bitfield_and_sample_counts() {
        for raw in [
            0x0000_0010u32,
            0x1000_003Cu32,
            0x2000_0000u32,
            0x5000_0008u32,
            0x9000_0008u32,
            0xFABC_1234u32,
        ] {
            let info = ChannelInfo::from_u32(raw);
            assert_eq!(info.to_u32(), raw);
        }

        // Step 1: 10 frames -> 10 samples
        assert_eq!(ChannelInfo::sampled(10, true, 0).num_samples(10), 10);
        // Step 2: 10 frames, last_interp=8 -> (8>>1) + (10-8) = 4 + 2 = 6 samples
        assert_eq!(ChannelInfo::sampled(8, true, 1).num_samples(10), 6);
        // Step 2: 9 frames, last_interp=8 -> (8>>1) + (9-8) = 4 + 1 = 5 samples
        assert_eq!(ChannelInfo::sampled(8, false, 1).num_samples(9), 5);
        // Step 4: 10 frames, last_interp=8 -> (8>>2) + (10-8) = 2 + 2 = 4 samples
        assert_eq!(ChannelInfo::sampled(8, true, 2).num_samples(10), 4);
        // Constant: 0 samples
        assert_eq!(ChannelInfo::constant().num_samples(10), 0);
    }

    #[test]
    fn test_srt_roundtrip_exact_and_rebase() {
        let track0 = MaterialTrack {
            scale_s: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(1.0),
            },
            scale_t: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(2.0),
            },
            rotation: RotationChannel::Sampled {
                info: ChannelInfo::sampled(5, false, 0),
                samples: vec![
                    RotationSample::new(Fixed1_3_12::from_f32(0.0), Fixed1_3_12::from_f32(1.0)),
                    RotationSample::new(Fixed1_3_12::from_f32(0.5), Fixed1_3_12::from_f32(0.866)),
                    RotationSample::new(Fixed1_3_12::from_f32(1.0), Fixed1_3_12::from_f32(0.0)),
                    RotationSample::new(Fixed1_3_12::from_f32(0.0), Fixed1_3_12::from_f32(-1.0)),
                    RotationSample::new(Fixed1_3_12::from_f32(-1.0), Fixed1_3_12::from_f32(0.0)),
                ],
            },
            // 5 fx32 samples (step 1)
            translation_s: ScalarChannel::Sampled32 {
                info: ChannelInfo::sampled(5, false, 0),
                samples: vec![
                    Fixed1_19_12::from_f32(0.0),
                    Fixed1_19_12::from_f32(0.25),
                    Fixed1_19_12::from_f32(0.5),
                    Fixed1_19_12::from_f32(0.75),
                    Fixed1_19_12::from_f32(1.0),
                ],
            },
            // Step 2, last_interp=4, num_frames=5 -> (4>>1) + (5-4) = 3 fx16 samples (odd count -> tests 4-byte padding!)
            translation_t: ScalarChannel::Sampled16 {
                info: ChannelInfo::sampled(4, true, 1),
                samples: vec![
                    Fixed1_3_12::from_f32(0.0),
                    Fixed1_3_12::from_f32(0.5),
                    Fixed1_3_12::from_f32(1.0),
                ],
            },
        };

        let track1 = MaterialTrack {
            scale_s: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(1.0),
            },
            scale_t: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(1.0),
            },
            rotation: RotationChannel::Constant {
                info: ChannelInfo::constant(),
                value: RotationSample::new(Fixed1_3_12::from_f32(0.0), Fixed1_3_12::from_f32(1.0)),
            },
            translation_s: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(0.0),
            },
            translation_t: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(0.0),
            },
        };

        let anim0 = build_material_animation_bytes(5, 0, TexMtxMode::Maya as u8, &[("water", track0)]);
        let anim1 = build_material_animation_bytes(1, 0, TexMtxMode::Max3ds as u8, &[("static_mat", track1)]);

        let srt_bytes = build_srt_bytes(&[("scroll", anim0), ("still", anim1)]);
        let container_bytes = build_nsbta_container_bytes(&srt_bytes);

        let mut container =
            Container::from_bytes(&container_bytes).expect("Failed to parse NSBTA container");

        // 1. Byte-exact roundtrip before rebase
        assert_eq!(container.to_bytes().unwrap(), container_bytes);

        // 2. Verify parsed values
        let srt = container.get_srt(0).expect("Missing SRT subfile");
        assert_eq!(srt.len(), 2);
        assert_eq!(
            srt.get_material_animation_name(0)
                .unwrap()
                .to_not_null_string()
                .unwrap(),
            "scroll"
        );
        let scroll = srt.get_material_animation(0).unwrap();
        assert_eq!(scroll.num_frames(), 5);
        assert_eq!(scroll.tex_mtx_mode_enum(), Some(TexMtxMode::Maya));
        assert_eq!(scroll.num_tracks(), 1);

        // Evaluate frame 1 (interpolated for step-2 translation_t between 0.0 and 0.5 -> 0.25)
        let eval1 = scroll.evaluate_track(0, 1).unwrap();
        assert!((eval1.scale_s - 1.0).abs() < 1e-3);
        assert!((eval1.scale_t - 2.0).abs() < 1e-3);
        assert!((eval1.rot_sin - 0.5).abs() < 1e-3);
        assert!((eval1.translation_s - 0.25).abs() < 1e-3);
        assert!((eval1.translation_t - 0.25).abs() < 1e-3);

        // 3. Byte-exact roundtrip AFTER rebase
        container.rebase();
        assert_eq!(container.to_bytes().unwrap(), container_bytes);
    }

    #[test]
    fn test_srt_size_changing_modifications_and_rebase() {
        let track0 = MaterialTrack {
            scale_s: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(1.0),
            },
            scale_t: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(1.0),
            },
            rotation: RotationChannel::Constant {
                info: ChannelInfo::constant(),
                value: RotationSample::new(Fixed1_3_12::from_f32(0.0), Fixed1_3_12::from_f32(1.0)),
            },
            translation_s: ScalarChannel::Sampled16 {
                info: ChannelInfo::sampled(2, true, 0),
                samples: vec![Fixed1_3_12::from_f32(0.0), Fixed1_3_12::from_f32(0.5)],
            },
            translation_t: ScalarChannel::Constant {
                info: ChannelInfo::constant(),
                value: Fixed1_19_12::from_f32(0.0),
            },
        };

        let track1 = track0.clone();

        let anim0 = build_material_animation_bytes(2, 0, 0, &[("mat0", track0)]);
        let anim1 = build_material_animation_bytes(2, 0, 1, &[("mat1", track1)]);
        let srt_bytes = build_srt_bytes(&[("a0", anim0), ("a1", anim1)]);
        let container_bytes = build_nsbta_container_bytes(&srt_bytes);
        let original_size = container_bytes.len();

        let mut container = Container::from_bytes(&container_bytes).unwrap();
        {
            let srt = container.get_srt_mut(0).unwrap();
            let anim = srt.get_material_animation_mut(0).unwrap();
            anim.set_num_frames(4);

            let track = anim.get_track_mut(0).unwrap();
            // Switch scale_s from Constant -> Sampled32 (4 samples = +16 bytes)
            track.scale_s = ScalarChannel::Sampled32 {
                info: ChannelInfo::sampled(4, false, 0),
                samples: vec![
                    Fixed1_19_12::from_f32(1.0),
                    Fixed1_19_12::from_f32(1.5),
                    Fixed1_19_12::from_f32(2.0),
                    Fixed1_19_12::from_f32(2.5),
                ],
            };
            // Extend translation_s from 2 fx16 (4 bytes) -> 4 fx16 (8 bytes, +4 bytes)
            track.translation_s = ScalarChannel::Sampled16 {
                info: ChannelInfo::sampled(4, true, 0),
                samples: vec![
                    Fixed1_3_12::from_f32(0.0),
                    Fixed1_3_12::from_f32(0.25),
                    Fixed1_3_12::from_f32(0.5),
                    Fixed1_3_12::from_f32(0.75),
                ],
            };
        }

        container.rebase();
        let modified_bytes = container.to_bytes().unwrap();
        assert_eq!(modified_bytes.len(), original_size + 16 + 4);

        // Re-parse modified container and verify both animations survived cleanly
        let mut reparsed = Container::from_bytes(&modified_bytes).unwrap();
        let srt = reparsed.get_srt(0).unwrap();

        let a0 = srt.get_material_animation(0).unwrap();
        assert_eq!(a0.num_frames(), 4);
        let eval3 = a0.evaluate_track(0, 3).unwrap();
        assert!((eval3.scale_s - 2.5).abs() < 1e-3);
        assert!((eval3.translation_s - 0.75).abs() < 1e-3);

        // Second animation must remain intact at its shifted offset
        let a1 = srt.get_material_animation(1).unwrap();
        assert_eq!(a1.num_frames(), 2);
        assert_eq!(a1.tex_mtx_mode_enum(), Some(TexMtxMode::Si3d));
        let eval_a1 = a1.evaluate_track(0, 1).unwrap();
        assert!((eval_a1.translation_s - 0.5).abs() < 1e-3);

        // Idempotent rebase + serialize
        reparsed.rebase();
        assert_eq!(reparsed.to_bytes().unwrap(), modified_bytes);
    }

    #[test]
    fn test_srt_invalid_inputs() {
        assert!(Srt::from_bytes(&[0u8; 4], DebugInfo { offset: 0 }).is_err());
        assert!(Srt::from_bytes(b"PAT0\x08\x00\x00\x00", DebugInfo { offset: 0 }).is_err());
        assert!(Srt::from_bytes(b"SRT0\xFF\x00\x00\x00", DebugInfo { offset: 0 }).is_err());
    }
}
