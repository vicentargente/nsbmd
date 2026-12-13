use crate::{
    error::AppError,
    traits::BinarySerializable,
    util::number::fixed_point::{fixed_1_19_12::Fixed1_19_12, fixed_1_3_12::Fixed1_3_12},
};

/// 4-byte channel descriptor bitfield (`ex: u32` in `NNSG3dResDictTexSRTAnmData`).
///
/// Bit layout:
/// - bits  0..15: `last_interp` (`u16`) — frame index where step-2/step-4 interpolation ends
/// - bits 16..27: `unknown_mid` (12 bits, typically 0)
/// - bit  28 (`0x1000_0000`): `is_fx16` — 1 = 16-bit (`Fixed1_3_12`), 0 = 32-bit (`Fixed1_19_12`)
/// - bit  29 (`0x2000_0000`): `is_const` — 1 = constant value in `val`, 0 = offset to sample array
/// - bits 30..31 (`0xC000_0000`): `frame_step` — 0 = step 1, 1 = step 2, 2 = step 4
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelInfo {
    pub last_interp: u16,
    pub unknown_mid: u16,
    pub is_fx16: bool,
    pub is_const: bool,
    pub frame_step: u8,
}

impl ChannelInfo {
    pub fn constant() -> Self {
        ChannelInfo {
            last_interp: 0,
            unknown_mid: 0,
            is_fx16: false,
            is_const: true,
            frame_step: 0,
        }
    }

    pub fn sampled(last_interp: u16, is_fx16: bool, frame_step: u8) -> Self {
        ChannelInfo {
            last_interp,
            unknown_mid: 0,
            is_fx16,
            is_const: false,
            frame_step: frame_step & 0x03,
        }
    }

    pub fn from_u32(val: u32) -> Self {
        ChannelInfo {
            last_interp: (val & 0xFFFF) as u16,
            unknown_mid: ((val >> 16) & 0x0FFF) as u16,
            is_fx16: (val & 0x1000_0000) != 0,
            is_const: (val & 0x2000_0000) != 0,
            frame_step: ((val >> 30) & 0x03) as u8,
        }
    }

    pub fn to_u32(&self) -> u32 {
        (self.last_interp as u32)
            | (((self.unknown_mid as u32) & 0x0FFF) << 16)
            | (if self.is_fx16 { 0x1000_0000 } else { 0 })
            | (if self.is_const { 0x2000_0000 } else { 0 })
            | (((self.frame_step as u32) & 0x03) << 30)
    }

    /// Computes the number of stored samples for a non-constant channel given the animation's `num_frames`.
    pub fn num_samples(&self, num_frames: u16) -> usize {
        if self.is_const {
            return 0;
        }
        if self.frame_step == 0 {
            num_frames as usize
        } else {
            let li = self.last_interp.min(num_frames) as usize;
            (li >> self.frame_step) + (num_frames as usize - li)
        }
    }

    /// Returns `(sample_index, next_sample_index, interp_t)` for evaluating `frame` in `0..num_frames`.
    pub fn sample_lookup(&self, frame: u16) -> (usize, usize, f32) {
        if self.frame_step == 0 || frame >= self.last_interp {
            let li = self.last_interp as usize;
            let idx = if self.frame_step == 0 {
                frame as usize
            } else {
                (li >> self.frame_step) + (frame as usize - li)
            };
            (idx, idx, 0.0)
        } else {
            let step = 1usize << self.frame_step;
            let idx = (frame as usize) >> self.frame_step;
            let rem = (frame as usize) & (step - 1);
            if rem == 0 {
                (idx, idx, 0.0)
            } else {
                (idx, idx + 1, rem as f32 / step as f32)
            }
        }
    }
}

/// Raw 8-byte channel descriptor stored inside `NameList<TrackDescriptor>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDescriptor {
    pub info: ChannelInfo,
    pub value_or_offset: u32,
}

impl ChannelDescriptor {
    pub const SIZE: usize = 8;

    pub fn new(info: ChannelInfo, value_or_offset: u32) -> Self {
        ChannelDescriptor {
            info,
            value_or_offset,
        }
    }
}

impl BinarySerializable for ChannelDescriptor {
    fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < Self::SIZE {
            return Err(AppError::new(
                "ChannelDescriptor needs at least 8 bytes to start reading",
            ));
        }

        let ex = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let value_or_offset = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);

        Ok(ChannelDescriptor {
            info: ChannelInfo::from_u32(ex),
            value_or_offset,
        })
    }

    fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buf = vec![0u8; Self::SIZE];
        self.write_bytes(&mut buf)?;
        Ok(buf)
    }

    fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < Self::SIZE {
            return Err(AppError::new(
                "Buffer is too small to write ChannelDescriptor",
            ));
        }

        buffer[0..4].copy_from_slice(&self.info.to_u32().to_le_bytes());
        buffer[4..8].copy_from_slice(&self.value_or_offset.to_le_bytes());
        Ok(())
    }

    fn size(&self) -> usize {
        Self::SIZE
    }
}

/// A scalar animation channel (used for `scale_s`, `scale_t`, `translation_s`, `translation_t`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScalarChannel {
    Constant {
        info: ChannelInfo,
        value: Fixed1_19_12,
    },
    Sampled32 {
        info: ChannelInfo,
        samples: Vec<Fixed1_19_12>,
    },
    Sampled16 {
        info: ChannelInfo,
        samples: Vec<Fixed1_3_12>,
    },
}

impl ScalarChannel {
    pub fn from_descriptor(
        desc: &ChannelDescriptor,
        num_frames: u16,
        anim_bytes: &[u8],
    ) -> Result<Self, AppError> {
        if desc.info.is_const {
            return Ok(ScalarChannel::Constant {
                info: desc.info,
                value: Fixed1_19_12::from_i32(desc.value_or_offset as i32),
            });
        }

        let count = desc.info.num_samples(num_frames);
        let start = desc.value_or_offset as usize;

        if desc.info.is_fx16 {
            let end = start + count * 2;
            if count > 0 && end > anim_bytes.len() {
                return Err(AppError::new(&format!(
                    "ScalarChannel fx16 samples out of bounds (start: {}, count: {}, buffer len: {})",
                    start,
                    count,
                    anim_bytes.len()
                )));
            }

            let mut samples = Vec::with_capacity(count);
            for i in 0..count {
                let off = start + i * 2;
                let raw = i16::from_le_bytes([anim_bytes[off], anim_bytes[off + 1]]);
                samples.push(Fixed1_3_12::from_i16(raw));
            }
            Ok(ScalarChannel::Sampled16 {
                info: desc.info,
                samples,
            })
        } else {
            let end = start + count * 4;
            if count > 0 && end > anim_bytes.len() {
                return Err(AppError::new(&format!(
                    "ScalarChannel fx32 samples out of bounds (start: {}, count: {}, buffer len: {})",
                    start,
                    count,
                    anim_bytes.len()
                )));
            }

            let mut samples = Vec::with_capacity(count);
            for i in 0..count {
                let off = start + i * 4;
                let raw = i32::from_le_bytes([
                    anim_bytes[off],
                    anim_bytes[off + 1],
                    anim_bytes[off + 2],
                    anim_bytes[off + 3],
                ]);
                samples.push(Fixed1_19_12::from_i32(raw));
            }
            Ok(ScalarChannel::Sampled32 {
                info: desc.info,
                samples,
            })
        }
    }

    pub fn is_const(&self) -> bool {
        matches!(self, ScalarChannel::Constant { .. })
    }

    pub fn info(&self) -> ChannelInfo {
        match self {
            ScalarChannel::Constant { info, .. }
            | ScalarChannel::Sampled32 { info, .. }
            | ScalarChannel::Sampled16 { info, .. } => *info,
        }
    }

    pub fn payload_size(&self) -> usize {
        match self {
            ScalarChannel::Constant { .. } => 0,
            ScalarChannel::Sampled32 { samples, .. } => samples.len() * 4,
            ScalarChannel::Sampled16 { samples, .. } => samples.len() * 2,
        }
    }

    pub fn to_descriptor(&self, offset: u32) -> ChannelDescriptor {
        match self {
            ScalarChannel::Constant { info, value } => {
                let mut fixed_info = *info;
                fixed_info.is_const = true;
                ChannelDescriptor::new(fixed_info, value.to_i32() as u32)
            }
            ScalarChannel::Sampled32 { info, .. } => {
                let mut fixed_info = *info;
                fixed_info.is_const = false;
                fixed_info.is_fx16 = false;
                ChannelDescriptor::new(fixed_info, offset)
            }
            ScalarChannel::Sampled16 { info, .. } => {
                let mut fixed_info = *info;
                fixed_info.is_const = false;
                fixed_info.is_fx16 = true;
                ChannelDescriptor::new(fixed_info, offset)
            }
        }
    }

    pub fn write_payload(&self, buffer: &mut [u8], offset: usize) -> Result<(), AppError> {
        match self {
            ScalarChannel::Constant { .. } => Ok(()),
            ScalarChannel::Sampled32 { samples, .. } => {
                let end = offset + samples.len() * 4;
                if !samples.is_empty() && end > buffer.len() {
                    return Err(AppError::new(
                        "Buffer too small to write ScalarChannel fx32 payload (did you forget to call rebase()?)",
                    ));
                }
                for (i, sample) in samples.iter().enumerate() {
                    let off = offset + i * 4;
                    buffer[off..off + 4].copy_from_slice(&sample.to_le_bytes());
                }
                Ok(())
            }
            ScalarChannel::Sampled16 { samples, .. } => {
                let end = offset + samples.len() * 2;
                if !samples.is_empty() && end > buffer.len() {
                    return Err(AppError::new(
                        "Buffer too small to write ScalarChannel fx16 payload (did you forget to call rebase()?)",
                    ));
                }
                for (i, sample) in samples.iter().enumerate() {
                    let off = offset + i * 2;
                    buffer[off..off + 2].copy_from_slice(&sample.to_le_bytes());
                }
                Ok(())
            }
        }
    }

    /// Evaluates the scalar channel at `frame` as `f32`, performing linear interpolation
    /// when `frame_step > 0`.
    pub fn evaluate(&self, frame: u16) -> Option<f32> {
        match self {
            ScalarChannel::Constant { value, .. } => Some(value.to_f32()),
            ScalarChannel::Sampled32 { info, samples } => {
                let (i0, i1, t) = info.sample_lookup(frame);
                let v0 = samples.get(i0)?.to_f32();
                if i0 == i1 {
                    Some(v0)
                } else {
                    let v1 = samples.get(i1).map(|v| v.to_f32()).unwrap_or(v0);
                    Some(v0 + (v1 - v0) * t)
                }
            }
            ScalarChannel::Sampled16 { info, samples } => {
                let (i0, i1, t) = info.sample_lookup(frame);
                let v0 = samples.get(i0)?.to_f32();
                if i0 == i1 {
                    Some(v0)
                } else {
                    let v1 = samples.get(i1).map(|v| v.to_f32()).unwrap_or(v0);
                    Some(v0 + (v1 - v0) * t)
                }
            }
        }
    }
}

/// A 4-byte packed `(sin, cos)` rotation sample (`fx16`, `fx16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationSample {
    pub sin: Fixed1_3_12,
    pub cos: Fixed1_3_12,
}

impl RotationSample {
    pub const SIZE: usize = 4;

    pub fn new(sin: Fixed1_3_12, cos: Fixed1_3_12) -> Self {
        RotationSample { sin, cos }
    }

    pub fn from_u32(raw: u32) -> Self {
        let sin = Fixed1_3_12::from_i16((raw & 0xFFFF) as i16);
        let cos = Fixed1_3_12::from_i16(((raw >> 16) & 0xFFFF) as i16);
        RotationSample { sin, cos }
    }

    pub fn to_u32(&self) -> u32 {
        (self.sin.to_i16() as u16 as u32) | ((self.cos.to_i16() as u16 as u32) << 16)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < Self::SIZE {
            return Err(AppError::new("RotationSample needs at least 4 bytes"));
        }
        let sin = Fixed1_3_12::from_i16(i16::from_le_bytes([bytes[0], bytes[1]]));
        let cos = Fixed1_3_12::from_i16(i16::from_le_bytes([bytes[2], bytes[3]]));
        Ok(RotationSample { sin, cos })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < Self::SIZE {
            return Err(AppError::new("Buffer is too small to write RotationSample"));
        }
        buffer[0..2].copy_from_slice(&self.sin.to_le_bytes());
        buffer[2..4].copy_from_slice(&self.cos.to_le_bytes());
        Ok(())
    }
}

/// Rotation animation channel storing packed `(sin, cos)` pairs (`Fixed1_3_12`, `Fixed1_3_12`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RotationChannel {
    Constant {
        info: ChannelInfo,
        value: RotationSample,
    },
    Sampled {
        info: ChannelInfo,
        samples: Vec<RotationSample>,
    },
}

impl RotationChannel {
    pub fn from_descriptor(
        desc: &ChannelDescriptor,
        num_frames: u16,
        anim_bytes: &[u8],
    ) -> Result<Self, AppError> {
        if desc.info.is_const {
            return Ok(RotationChannel::Constant {
                info: desc.info,
                value: RotationSample::from_u32(desc.value_or_offset),
            });
        }

        let count = desc.info.num_samples(num_frames);
        let start = desc.value_or_offset as usize;
        let end = start + count * RotationSample::SIZE;
        if count > 0 && end > anim_bytes.len() {
            return Err(AppError::new(&format!(
                "RotationChannel samples out of bounds (start: {}, count: {}, buffer len: {})",
                start,
                count,
                anim_bytes.len()
            )));
        }

        let mut samples = Vec::with_capacity(count);
        for i in 0..count {
            let off = start + i * RotationSample::SIZE;
            samples.push(RotationSample::from_bytes(
                &anim_bytes[off..off + RotationSample::SIZE],
            )?);
        }

        Ok(RotationChannel::Sampled {
            info: desc.info,
            samples,
        })
    }

    pub fn is_const(&self) -> bool {
        matches!(self, RotationChannel::Constant { .. })
    }

    pub fn info(&self) -> ChannelInfo {
        match self {
            RotationChannel::Constant { info, .. } | RotationChannel::Sampled { info, .. } => *info,
        }
    }

    pub fn payload_size(&self) -> usize {
        match self {
            RotationChannel::Constant { .. } => 0,
            RotationChannel::Sampled { samples, .. } => samples.len() * RotationSample::SIZE,
        }
    }

    pub fn to_descriptor(&self, offset: u32) -> ChannelDescriptor {
        match self {
            RotationChannel::Constant { info, value } => {
                let mut fixed_info = *info;
                fixed_info.is_const = true;
                ChannelDescriptor::new(fixed_info, value.to_u32())
            }
            RotationChannel::Sampled { info, .. } => {
                let mut fixed_info = *info;
                fixed_info.is_const = false;
                ChannelDescriptor::new(fixed_info, offset)
            }
        }
    }

    pub fn write_payload(&self, buffer: &mut [u8], offset: usize) -> Result<(), AppError> {
        match self {
            RotationChannel::Constant { .. } => Ok(()),
            RotationChannel::Sampled { samples, .. } => {
                let end = offset + samples.len() * RotationSample::SIZE;
                if !samples.is_empty() && end > buffer.len() {
                    return Err(AppError::new(
                        "Buffer too small to write RotationChannel payload (did you forget to call rebase()?)",
                    ));
                }
                for (i, sample) in samples.iter().enumerate() {
                    let off = offset + i * RotationSample::SIZE;
                    sample.write_bytes(&mut buffer[off..off + RotationSample::SIZE])?;
                }
                Ok(())
            }
        }
    }

    /// Evaluates the rotation channel at `frame`, returning `(sin, cos)` as `f32`.
    pub fn evaluate(&self, frame: u16) -> Option<(f32, f32)> {
        match self {
            RotationChannel::Constant { value, .. } => Some((value.sin.to_f32(), value.cos.to_f32())),
            RotationChannel::Sampled { info, samples } => {
                let (i0, i1, t) = info.sample_lookup(frame);
                let s0 = samples.get(i0)?;
                if i0 == i1 {
                    Some((s0.sin.to_f32(), s0.cos.to_f32()))
                } else {
                    let s1 = samples.get(i1).unwrap_or(s0);
                    let sin = s0.sin.to_f32() + (s1.sin.to_f32() - s0.sin.to_f32()) * t;
                    let cos = s0.cos.to_f32() + (s1.cos.to_f32() - s0.cos.to_f32()) * t;
                    Some((sin, cos))
                }
            }
        }
    }
}
