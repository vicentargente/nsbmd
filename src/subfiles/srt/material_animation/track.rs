use crate::{
    error::AppError,
    subfiles::srt::material_animation::channel::{
        ChannelDescriptor, RotationChannel, ScalarChannel,
    },
    traits::BinarySerializable,
};

/// 40-byte track descriptor stored in `MaterialAnimation`'s `NameList<TrackDescriptor>`.
/// Corresponds to `NNSG3dResDictTexSRTAnmData`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackDescriptor {
    pub scale_s: ChannelDescriptor,
    pub scale_t: ChannelDescriptor,
    pub rotation: ChannelDescriptor,
    pub translation_s: ChannelDescriptor,
    pub translation_t: ChannelDescriptor,
}

impl TrackDescriptor {
    pub const SIZE: usize = ChannelDescriptor::SIZE * 5; // 40 bytes
}

impl BinarySerializable for TrackDescriptor {
    fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < Self::SIZE {
            return Err(AppError::new(
                "TrackDescriptor needs at least 40 bytes to start reading",
            ));
        }

        let scale_s = ChannelDescriptor::from_bytes(&bytes[0..8])?;
        let scale_t = ChannelDescriptor::from_bytes(&bytes[8..16])?;
        let rotation = ChannelDescriptor::from_bytes(&bytes[16..24])?;
        let translation_s = ChannelDescriptor::from_bytes(&bytes[24..32])?;
        let translation_t = ChannelDescriptor::from_bytes(&bytes[32..40])?;

        Ok(TrackDescriptor {
            scale_s,
            scale_t,
            rotation,
            translation_s,
            translation_t,
        })
    }

    fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buf = vec![0u8; Self::SIZE];
        self.write_bytes(&mut buf)?;
        Ok(buf)
    }

    fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < Self::SIZE {
            return Err(AppError::new("Buffer is too small to write TrackDescriptor"));
        }

        self.scale_s.write_bytes(&mut buffer[0..8])?;
        self.scale_t.write_bytes(&mut buffer[8..16])?;
        self.rotation.write_bytes(&mut buffer[16..24])?;
        self.translation_s.write_bytes(&mut buffer[24..32])?;
        self.translation_t.write_bytes(&mut buffer[32..40])?;

        Ok(())
    }

    fn size(&self) -> usize {
        Self::SIZE
    }
}

/// Evaluated texture SRT transform for a material track at a specific frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvaluatedSrt {
    pub scale_s: f32,
    pub scale_t: f32,
    pub rot_sin: f32,
    pub rot_cos: f32,
    pub translation_s: f32,
    pub translation_t: f32,
}

/// Decoded material SRT animation track containing all 5 channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialTrack {
    pub scale_s: ScalarChannel,
    pub scale_t: ScalarChannel,
    pub rotation: RotationChannel,
    pub translation_s: ScalarChannel,
    pub translation_t: ScalarChannel,
}

impl MaterialTrack {
    pub fn from_descriptor(
        desc: &TrackDescriptor,
        num_frames: u16,
        anim_bytes: &[u8],
    ) -> Result<Self, AppError> {
        let scale_s = ScalarChannel::from_descriptor(&desc.scale_s, num_frames, anim_bytes)?;
        let scale_t = ScalarChannel::from_descriptor(&desc.scale_t, num_frames, anim_bytes)?;
        let rotation = RotationChannel::from_descriptor(&desc.rotation, num_frames, anim_bytes)?;
        let translation_s =
            ScalarChannel::from_descriptor(&desc.translation_s, num_frames, anim_bytes)?;
        let translation_t =
            ScalarChannel::from_descriptor(&desc.translation_t, num_frames, anim_bytes)?;

        Ok(MaterialTrack {
            scale_s,
            scale_t,
            rotation,
            translation_s,
            translation_t,
        })
    }

    /// Evaluates all 5 SRT channels at `frame`.
    pub fn evaluate(&self, frame: u16) -> Option<EvaluatedSrt> {
        let scale_s = self.scale_s.evaluate(frame)?;
        let scale_t = self.scale_t.evaluate(frame)?;
        let (rot_sin, rot_cos) = self.rotation.evaluate(frame)?;
        let translation_s = self.translation_s.evaluate(frame)?;
        let translation_t = self.translation_t.evaluate(frame)?;

        Some(EvaluatedSrt {
            scale_s,
            scale_t,
            rot_sin,
            rot_cos,
            translation_s,
            translation_t,
        })
    }
}
