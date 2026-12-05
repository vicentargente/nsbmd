use crate::{
    data_structures::name_list::NameList,
    debug_info::DebugInfo,
    error::AppError,
    subfiles::jnt::animation::Animation,
    util::number::alignment::get_4_byte_alignment,
};

pub mod animation;

#[derive(Debug, Clone)]
pub struct Jnt {
    stamp: [u8; 4],
    filesize: u32,
    animations: NameList<u32>,

    // Actual data
    animations_data: Vec<Animation>,

    // Debug info
    _debug_info: DebugInfo,
}

impl Jnt {
    pub fn from_bytes(bytes: &[u8], debug_info: DebugInfo) -> Result<Jnt, AppError> {
        if bytes.len() < 8 {
            return Err(AppError::new("JNT needs at least 8 bytes to start reading"));
        }

        let stamp = [bytes[0], bytes[1], bytes[2], bytes[3]];
        let filesize = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);

        if bytes.len() < filesize as usize {
            return Err(AppError::new(&format!("JNT needs at least {} bytes", filesize)));
        }

        let bytes = &bytes[..filesize as usize];
        let animations = NameList::from_bytes(&bytes[8..])?;

        // Actual data
        let mut animations_data = Vec::with_capacity(animations.len());
        if animations.len() > 0 {
            let last_animation_offset = animations
                .get_data_last()
                .copied()
                .ok_or_else(|| AppError::new("UNREACHABLE: Trying to extract last animation from empty animation list"))?;

            let last_interval = (last_animation_offset, filesize);

            for (animation_offset, animation_end) in animations
                .data_windows(2)
                .map(|w| (w[0], w[1]))
                .chain([last_interval])
            {
                let anim_slice = &bytes[animation_offset as usize..animation_end as usize];
                let animation_data = Animation::from_bytes_exact(
                    anim_slice,
                    debug_info.derive_new_from_offset(animation_offset),
                )?;
                animations_data.push(animation_data);
            }
        }

        Ok(Jnt {
            stamp,
            filesize,
            animations,
            animations_data,
            _debug_info: debug_info,
        })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new("Buffer is too small to write JNT"));
        }

        buffer[0..4].copy_from_slice(&self.stamp);
        buffer[4..8].copy_from_slice(&self.filesize.to_le_bytes());
        self.animations.write_bytes(&mut buffer[8..])?;

        for (i, &offset) in self.animations.data_iter().enumerate() {
            let offset = offset as usize;
            let animation = &self.animations_data[i];
            animation.write_bytes(&mut buffer[offset..])?;
        }

        Ok(())
    }

    pub fn rebase(&mut self) {
        if self.animations.len() != self.animations_data.len() {
            panic!("Unexpected mismatch between animations header and animations data");
        }

        self.animations.rebase();

        let mut prev_offset = (8 + self.animations.size()) as u32;
        let mut prev_size = 0u32;

        let iter = self.animations.data_iter_mut().zip(self.animations_data.iter_mut());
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

    pub fn get_animation(&self, index: usize) -> Option<&Animation> {
        self.animations_data.get(index)
    }

    pub fn get_animation_mut(&mut self, index: usize) -> Option<&mut Animation> {
        self.animations_data.get_mut(index)
    }

    pub fn animation_iter(&self) -> impl Iterator<Item = &Animation> {
        self.animations_data.iter()
    }

    pub fn animation_iter_mut(&mut self) -> impl Iterator<Item = &mut Animation> {
        self.animations_data.iter_mut()
    }
}

// #[cfg(test)]
// mod tests {
//     use super::*;

//     #[test]
//     fn test_read_and_rebase_jnt() {
//         let animation_bytes = include_bytes!("../../../assets/eff10321010.nsbca");
//         let debug_info = DebugInfo { offset: 20 };
//         let jnt_bytes = &animation_bytes[20..20 + 17260];

//         let mut jnt = Jnt::from_bytes(jnt_bytes, debug_info.clone()).expect("Failed to parse JNT");
//         assert_eq!(jnt.animations.len(), 1);

//         let anim = jnt.get_animation(0).expect("Missing animation 0");
//         assert_eq!(anim.num_frames(), 117);
//         assert_eq!(anim.tracks().len(), 18);
//         assert_eq!(anim.pivot_matrices().len(), 190);
//         assert_eq!(anim.basis_matrices().len(), 874);

//         // Test Pivot Matrix to 3x3 evaluation
//         let p_mat = anim.pivot_matrices()[0].to_matrix().expect("Failed pivot to_matrix");
//         assert_eq!(p_mat.width(), 3);
//         assert_eq!(p_mat.height(), 3);

//         // Test Basis Matrix to 3x3 evaluation
//         let b_mat = anim.basis_matrices()[0].to_matrix().expect("Failed basis to_matrix");
//         assert_eq!(b_mat.width(), 3);
//         assert_eq!(b_mat.height(), 3);

//         // Test rebase and serialization
//         jnt.rebase();
//         let serialized = jnt.to_bytes().expect("Failed to serialize JNT");
//         assert_eq!(serialized.len(), jnt.size());

//         // Test that serialized bytes can be re-parsed losslessly
//         let mut jnt2 = Jnt::from_bytes(&serialized, debug_info).expect("Failed to re-parse serialized JNT");
//         assert_eq!(jnt2.animations.len(), 1);

//         let anim2 = jnt2.get_animation(0).expect("Missing animation 0");
//         assert_eq!(anim2.num_frames(), 117);
//         assert_eq!(anim2.tracks().len(), 18);
//         assert_eq!(anim2.pivot_matrices().len(), 190);
//         assert_eq!(anim2.basis_matrices().len(), 874);

//         jnt2.rebase();
//         let serialized2 = jnt2.to_bytes().expect("Failed to serialize JNT second time");
//         assert_eq!(serialized, serialized2);
//     }

//     #[test]
//     fn test_read_and_rebase_firetornado_cam() {
//         let animation_bytes = include_bytes!("../../../assets/firetornado_cam.nsbca");
//         let debug_info = DebugInfo { offset: 20 };
//         let jnt_bytes = &animation_bytes[20..20 + 3476];

//         let mut jnt = Jnt::from_bytes(jnt_bytes, debug_info.clone()).expect("Failed to parse JNT");
//         assert_eq!(jnt.animations.len(), 1);

//         let anim = jnt.get_animation(0).expect("Missing animation 0");
//         assert_eq!(anim.num_frames(), 72);
//         assert_eq!(anim.tracks().len(), 4);
//         assert_eq!(anim.pivot_matrices().len(), 71);
//         assert_eq!(anim.basis_matrices().len(), 71);

//         // Test Pivot Matrix to 3x3 evaluation
//         let p_mat = anim.pivot_matrices()[0].to_matrix().expect("Failed pivot to_matrix");
//         assert_eq!(p_mat.width(), 3);
//         assert_eq!(p_mat.height(), 3);

//         // Test Basis Matrix to 3x3 evaluation
//         let b_mat = anim.basis_matrices()[0].to_matrix().expect("Failed basis to_matrix");
//         assert_eq!(b_mat.width(), 3);
//         assert_eq!(b_mat.height(), 3);

//         // Test rebase and serialization
//         jnt.rebase();
//         let serialized = jnt.to_bytes().expect("Failed to serialize JNT");
//         assert_eq!(serialized.len(), jnt.size());

//         // Test that serialized bytes can be re-parsed losslessly
//         let mut jnt2 = Jnt::from_bytes(&serialized, debug_info).expect("Failed to re-parse serialized JNT");
//         assert_eq!(jnt2.animations.len(), 1);

//         let anim2 = jnt2.get_animation(0).expect("Missing animation 0");
//         assert_eq!(anim2.num_frames(), 72);
//         assert_eq!(anim2.tracks().len(), 4);
//         assert_eq!(anim2.pivot_matrices().len(), 71);
//         assert_eq!(anim2.basis_matrices().len(), 71);

//         jnt2.rebase();
//         let serialized2 = jnt2.to_bytes().expect("Failed to serialize JNT second time");
//         assert_eq!(serialized, serialized2);
//     }
// }
