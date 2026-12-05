use crate::{
    error::AppError,
    subfiles::jnt::animation::curve::{
        RotationCurve, ScaleCurve, TranslationCurve,
    },
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TrackCurveOffsets {
    pub trans_x: u32,
    pub trans_y: u32,
    pub trans_z: u32,
    pub rot: u32,
    pub scale_x: u32,
    pub scale_y: u32,
    pub scale_z: u32,
}

#[derive(Debug, Clone)]
pub struct AnimationTrack {
    pub target_index: u8,
    pub translation_x: TranslationCurve,
    pub translation_y: TranslationCurve,
    pub translation_z: TranslationCurve,
    pub rotation: RotationCurve,
    pub scale_x: ScaleCurve,
    pub scale_y: ScaleCurve,
    pub scale_z: ScaleCurve,
}

impl AnimationTrack {
    pub fn from_bytes(
        track_offset: usize,
        anim_bytes: &[u8],
        sampled_curve_offsets: &mut Vec<usize>,
    ) -> Result<AnimationTrack, AppError> {
        if track_offset + 4 > anim_bytes.len() {
            return Err(AppError::new("Track offset is out of bounds"));
        }

        let flags = u16::from_le_bytes([anim_bytes[track_offset], anim_bytes[track_offset + 1]]);
        let target_index = anim_bytes[track_offset + 3];
        let mut pos = track_offset + 4;

        let no_channels = (flags & 1) != 0;
        let has_trans = !no_channels && (flags & 0x06) == 0;
        let has_rot = !no_channels && (flags & 0x00C0) == 0;
        let has_scale = !no_channels && (flags & 0x0600) == 0;

        let translation_x = TranslationCurve::from_bytes(
            has_trans,
            (flags & (1 << 3)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let translation_y = TranslationCurve::from_bytes(
            has_trans,
            (flags & (1 << 4)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let translation_z = TranslationCurve::from_bytes(
            has_trans,
            (flags & (1 << 5)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let rotation = RotationCurve::from_bytes(
            has_rot,
            (flags & (1 << 8)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let scale_x = ScaleCurve::from_bytes(
            has_scale,
            (flags & (1 << 11)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let scale_y = ScaleCurve::from_bytes(
            has_scale,
            (flags & (1 << 12)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        let scale_z = ScaleCurve::from_bytes(
            has_scale,
            (flags & (1 << 13)) != 0,
            anim_bytes,
            &mut pos,
            anim_bytes,
            sampled_curve_offsets,
        )?;

        Ok(AnimationTrack {
            target_index,
            translation_x,
            translation_y,
            translation_z,
            rotation,
            scale_x,
            scale_y,
            scale_z,
        })
    }

    pub fn compute_flags(&self) -> u16 {
        let has_trans = !matches!(
            (&self.translation_x, &self.translation_y, &self.translation_z),
            (TranslationCurve::None, TranslationCurve::None, TranslationCurve::None)
        );
        let has_rot = !matches!(self.rotation, RotationCurve::None);
        let has_scale = !matches!(
            (&self.scale_x, &self.scale_y, &self.scale_z),
            (ScaleCurve::None, ScaleCurve::None, ScaleCurve::None)
        );

        if !has_trans && !has_rot && !has_scale {
            return 0x3b7b; // Bit 0 = No channels, with all individual channels masked as constant/disabled
        }

        let mut flags = 0u16;

        if !has_trans {
            flags |= (1 << 1) | (1 << 3) | (1 << 4) | (1 << 5); // 0x003a: No translation + const XYZ
        } else {
            if matches!(self.translation_x, TranslationCurve::Constant(_)) {
                flags |= 1 << 3;
            }
            if matches!(self.translation_y, TranslationCurve::Constant(_)) {
                flags |= 1 << 4;
            }
            if matches!(self.translation_z, TranslationCurve::Constant(_)) {
                flags |= 1 << 5;
            }
        }

        if !has_rot {
            flags |= (1 << 6) | (1 << 8); // 0x0140: No rotation + const ROT
        } else if matches!(self.rotation, RotationCurve::Constant(_)) {
            flags |= 1 << 8;
        }

        if !has_scale {
            flags |= (1 << 9) | (1 << 11) | (1 << 12) | (1 << 13); // 0x3a00: No scale + const XYZ
        } else {
            if matches!(self.scale_x, ScaleCurve::Constant { .. }) {
                flags |= 1 << 11;
            }
            if matches!(self.scale_y, ScaleCurve::Constant { .. }) {
                flags |= 1 << 12;
            }
            if matches!(self.scale_z, ScaleCurve::Constant { .. }) {
                flags |= 1 << 13;
            }
        }

        flags
    }

    pub fn descriptor_size(&self) -> usize {
        4 + self.translation_x.descriptor_size()
            + self.translation_y.descriptor_size()
            + self.translation_z.descriptor_size()
            + self.rotation.descriptor_size()
            + self.scale_x.descriptor_size()
            + self.scale_y.descriptor_size()
            + self.scale_z.descriptor_size()
    }

    pub fn write_descriptor(
        &self,
        buffer: &mut [u8],
        offsets: &TrackCurveOffsets,
    ) -> Result<(), AppError> {
        let flags = self.compute_flags();
        buffer[0..2].copy_from_slice(&flags.to_le_bytes());
        buffer[2] = 0;
        buffer[3] = self.target_index;

        let mut pos = 4;
        self.translation_x.write_descriptor(buffer, &mut pos, offsets.trans_x)?;
        self.translation_y.write_descriptor(buffer, &mut pos, offsets.trans_y)?;
        self.translation_z.write_descriptor(buffer, &mut pos, offsets.trans_z)?;
        self.rotation.write_descriptor(buffer, &mut pos, offsets.rot)?;
        self.scale_x.write_descriptor(buffer, &mut pos, offsets.scale_x)?;
        self.scale_y.write_descriptor(buffer, &mut pos, offsets.scale_y)?;
        self.scale_z.write_descriptor(buffer, &mut pos, offsets.scale_z)?;

        Ok(())
    }
}
