use crate::{
    error::AppError,
    util::number::fixed_point::{
        fixed_1_3_12::Fixed1_3_12,
        fixed_1_19_12::Fixed1_19_12,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationIndex {
    Pivot(usize),
    Basis(usize),
}

impl RotationIndex {
    pub fn from_u16(val: u16) -> Self {
        if (val & 0x8000) != 0 {
            RotationIndex::Pivot((val & 0x7FFF) as usize)
        } else {
            RotationIndex::Basis(val as usize)
        }
    }

    pub fn to_u16(&self) -> u16 {
        match *self {
            RotationIndex::Pivot(idx) => (idx as u16) | 0x8000,
            RotationIndex::Basis(idx) => (idx as u16) & 0x7FFF,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInfo {
    pub start_frame: u16,
    pub end_frame: u16,
    pub data_width: u8,   // 0 = 32-bit, 1 = 16-bit
    pub sample_rate: u8,  // (2^sample_rate) 0 = 1 frame, 1 = 2 frames, 2 = 4 frames, 3 = 8 frames, ...
}

impl FrameInfo {
    pub fn from_u32(val: u32) -> Self {
        FrameInfo {
            start_frame: (val & 0xFFFF) as u16,
            end_frame: ((val >> 16) & 0x0FFF) as u16,
            data_width: ((val >> 28) & 0x03) as u8,
            sample_rate: ((val >> 30) & 0x03) as u8,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < 4 {
            return Err(AppError::new("FrameInfo needs at least 4 bytes"));
        }
        Ok(Self::from_u32(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < 4 {
            return Err(AppError::new("Buffer too small for FrameInfo"));
        }
        buffer[0..4].copy_from_slice(&self.to_u32().to_le_bytes());
        Ok(())
    }

    pub fn to_u32(&self) -> u32 {
        (self.start_frame as u32)
            | ((self.end_frame as u32 & 0x0FFF) << 16)
            | ((self.data_width as u32 & 0x03) << 28)
            | ((self.sample_rate as u32 & 0x03) << 30)
    }

    pub fn num_samples(&self) -> usize {
        if self.end_frame <= self.start_frame {
            0
        } else {
            ((self.end_frame - self.start_frame) >> self.sample_rate) as usize
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationCurve {
    None,
    Constant(Fixed1_19_12),
    Sampled {
        frame_info: FrameInfo,
        samples_32: Option<Vec<Fixed1_19_12>>,
        samples_16: Option<Vec<Fixed1_3_12>>,
    },
}

impl TranslationCurve {
    pub fn from_bytes(
        is_active: bool,
        is_const: bool,
        bytes: &[u8],
        pos: &mut usize,
        anim_bytes: &[u8],
        sampled_curve_offsets: &mut Vec<usize>,
    ) -> Result<Self, AppError> {
        if !is_active {
            return Ok(TranslationCurve::None);
        }

        if is_const {
            if *pos + 4 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for const translation"));
            }
            let val = Fixed1_19_12::from(i32::from_le_bytes([
                bytes[*pos], bytes[*pos + 1], bytes[*pos + 2], bytes[*pos + 3],
            ]));
            *pos += 4;
            Ok(TranslationCurve::Constant(val))
        } else {
            if *pos + 8 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for sampled translation header"));
            }
            let frame_info = FrameInfo::from_bytes(&bytes[*pos..*pos + 4])?;
            let c_off = u32::from_le_bytes([
                bytes[*pos + 4], bytes[*pos + 5], bytes[*pos + 6], bytes[*pos + 7],
            ]) as usize;
            *pos += 8;
            sampled_curve_offsets.push(c_off);

            let count = frame_info.num_samples();
            if frame_info.data_width == 0 {
                if c_off + count * 4 > anim_bytes.len() {
                    return Err(AppError::new("Sampled translation 32-bit data out of bounds"));
                }
                let mut samples = Vec::with_capacity(count);
                for s in 0..count {
                    let sp = c_off + s * 4;
                    samples.push(Fixed1_19_12::from(i32::from_le_bytes([
                        anim_bytes[sp], anim_bytes[sp + 1], anim_bytes[sp + 2], anim_bytes[sp + 3],
                    ])));
                }
                Ok(TranslationCurve::Sampled {
                    frame_info,
                    samples_32: Some(samples),
                    samples_16: None,
                })
            } else {
                if c_off + count * 2 > anim_bytes.len() {
                    return Err(AppError::new("Sampled translation 16-bit data out of bounds"));
                }
                let mut samples = Vec::with_capacity(count);
                for s in 0..count {
                    let sp = c_off + s * 2;
                    samples.push(Fixed1_3_12::from(i16::from_le_bytes([
                        anim_bytes[sp], anim_bytes[sp + 1],
                    ])));
                }
                Ok(TranslationCurve::Sampled {
                    frame_info,
                    samples_32: None,
                    samples_16: Some(samples),
                })
            }
        }
    }

    pub fn descriptor_size(&self) -> usize {
        match self {
            TranslationCurve::None => 0,
            TranslationCurve::Constant(_) => 4,
            TranslationCurve::Sampled { .. } => 8,
        }
    }

    pub fn payload_size(&self) -> usize {
        match self {
            TranslationCurve::Sampled { frame_info, samples_32, .. } => {
                frame_info.num_samples() * if samples_32.is_some() { 4 } else { 2 }
            }
            _ => 0,
        }
    }

    pub fn write_descriptor(
        &self,
        buffer: &mut [u8],
        pos: &mut usize,
        curve_offset: u32,
    ) -> Result<(), AppError> {
        match self {
            TranslationCurve::Constant(val) => {
                buffer[*pos..*pos + 4].copy_from_slice(&val.to_le_bytes());
                *pos += 4;
            }
            TranslationCurve::Sampled { frame_info, .. } => {
                frame_info.write_bytes(&mut buffer[*pos..*pos + 4])?;
                buffer[*pos + 4..*pos + 8].copy_from_slice(&curve_offset.to_le_bytes());
                *pos += 8;
            }
            TranslationCurve::None => {}
        }
        Ok(())
    }

    pub fn write_payload(&self, buffer: &mut [u8], mut offset: usize) -> Result<(), AppError> {
        match self {
            TranslationCurve::Sampled { samples_32, samples_16, .. } => {
                if let Some(s32) = samples_32 {
                    for s in s32 {
                        buffer[offset..offset + 4].copy_from_slice(&s.to_le_bytes());
                        offset += 4;
                    }
                } else if let Some(s16) = samples_16 {
                    for s in s16 {
                        buffer[offset..offset + 2].copy_from_slice(&s.to_le_bytes());
                        offset += 2;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RotationCurve {
    None,
    Constant(RotationIndex),
    Sampled {
        frame_info: FrameInfo,
        samples: Vec<RotationIndex>,
    },
}

impl RotationCurve {
    pub fn from_bytes(
        is_active: bool,
        is_const: bool,
        bytes: &[u8],
        pos: &mut usize,
        anim_bytes: &[u8],
        sampled_curve_offsets: &mut Vec<usize>,
    ) -> Result<Self, AppError> {
        if !is_active {
            return Ok(RotationCurve::None);
        }

        if is_const {
            if *pos + 4 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for const rotation"));
            }
            let raw = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]);
            *pos += 4; // 2 bytes index + 2 bytes padding
            Ok(RotationCurve::Constant(RotationIndex::from_u16(raw)))
        } else {
            if *pos + 8 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for sampled rotation header"));
            }
            let frame_info = FrameInfo::from_bytes(&bytes[*pos..*pos + 4])?;
            let c_off = u32::from_le_bytes([
                bytes[*pos + 4], bytes[*pos + 5], bytes[*pos + 6], bytes[*pos + 7],
            ]) as usize;
            *pos += 8;
            sampled_curve_offsets.push(c_off);

            let count = frame_info.num_samples();
            if c_off + count * 2 > anim_bytes.len() {
                return Err(AppError::new("Sampled rotation data out of bounds"));
            }
            let mut samples = Vec::with_capacity(count);
            for s in 0..count {
                let sp = c_off + s * 2;
                let raw = u16::from_le_bytes([anim_bytes[sp], anim_bytes[sp + 1]]);
                samples.push(RotationIndex::from_u16(raw));
            }
            Ok(RotationCurve::Sampled { frame_info, samples })
        }
    }

    pub fn descriptor_size(&self) -> usize {
        match self {
            RotationCurve::None => 0,
            RotationCurve::Constant(_) => 4,
            RotationCurve::Sampled { .. } => 8,
        }
    }

    pub fn payload_size(&self) -> usize {
        match self {
            RotationCurve::Sampled { frame_info, .. } => frame_info.num_samples() * 2,
            _ => 0,
        }
    }

    pub fn write_descriptor(
        &self,
        buffer: &mut [u8],
        pos: &mut usize,
        curve_offset: u32,
    ) -> Result<(), AppError> {
        match self {
            RotationCurve::Constant(idx) => {
                buffer[*pos..*pos + 2].copy_from_slice(&idx.to_u16().to_le_bytes());
                buffer[*pos + 2..*pos + 4].copy_from_slice(&[0, 0]);
                *pos += 4;
            }
            RotationCurve::Sampled { frame_info, .. } => {
                frame_info.write_bytes(&mut buffer[*pos..*pos + 4])?;
                buffer[*pos + 4..*pos + 8].copy_from_slice(&curve_offset.to_le_bytes());
                *pos += 8;
            }
            RotationCurve::None => {}
        }
        Ok(())
    }

    pub fn write_payload(&self, buffer: &mut [u8], mut offset: usize) -> Result<(), AppError> {
        match self {
            RotationCurve::Sampled { samples, .. } => {
                for s in samples {
                    buffer[offset..offset + 2].copy_from_slice(&s.to_u16().to_le_bytes());
                    offset += 2;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleCurve {
    None,
    Constant {
        value: Fixed1_19_12,
        unknown: Fixed1_19_12,
    },
    Sampled {
        frame_info: FrameInfo,
        samples_32: Option<Vec<(Fixed1_19_12, Fixed1_19_12)>>,
        samples_16: Option<Vec<(Fixed1_3_12, Fixed1_3_12)>>,
    },
}

impl ScaleCurve {
    pub fn from_bytes(
        is_active: bool,
        is_const: bool,
        bytes: &[u8],
        pos: &mut usize,
        anim_bytes: &[u8],
        sampled_curve_offsets: &mut Vec<usize>,
    ) -> Result<Self, AppError> {
        if !is_active {
            return Ok(ScaleCurve::None);
        }

        if is_const {
            if *pos + 8 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for const scale"));
            }
            let val = Fixed1_19_12::from(i32::from_le_bytes([
                bytes[*pos], bytes[*pos + 1], bytes[*pos + 2], bytes[*pos + 3],
            ]));
            let unk = Fixed1_19_12::from(i32::from_le_bytes([
                bytes[*pos + 4], bytes[*pos + 5], bytes[*pos + 6], bytes[*pos + 7],
            ]));
            *pos += 8;
            Ok(ScaleCurve::Constant { value: val, unknown: unk })
        } else {
            if *pos + 8 > bytes.len() {
                return Err(AppError::new("Track buffer out of bounds for sampled scale header"));
            }
            let frame_info = FrameInfo::from_bytes(&bytes[*pos..*pos + 4])?;
            let c_off = u32::from_le_bytes([
                bytes[*pos + 4], bytes[*pos + 5], bytes[*pos + 6], bytes[*pos + 7],
            ]) as usize;
            *pos += 8;
            sampled_curve_offsets.push(c_off);

            let count = frame_info.num_samples();
            if frame_info.data_width == 0 {
                if c_off + count * 8 > anim_bytes.len() {
                    return Err(AppError::new("Sampled scale 32-bit data out of bounds"));
                }
                let mut samples = Vec::with_capacity(count);
                for s in 0..count {
                    let sp = c_off + s * 8;
                    let v = Fixed1_19_12::from(i32::from_le_bytes([
                        anim_bytes[sp], anim_bytes[sp + 1], anim_bytes[sp + 2], anim_bytes[sp + 3],
                    ]));
                    let u = Fixed1_19_12::from(i32::from_le_bytes([
                        anim_bytes[sp + 4], anim_bytes[sp + 5], anim_bytes[sp + 6], anim_bytes[sp + 7],
                    ]));
                    samples.push((v, u));
                }
                Ok(ScaleCurve::Sampled {
                    frame_info,
                    samples_32: Some(samples),
                    samples_16: None,
                })
            } else {
                if c_off + count * 4 > anim_bytes.len() {
                    return Err(AppError::new("Sampled scale 16-bit data out of bounds"));
                }
                let mut samples = Vec::with_capacity(count);
                for s in 0..count {
                    let sp = c_off + s * 4;
                    let v = Fixed1_3_12::from(i16::from_le_bytes([
                        anim_bytes[sp], anim_bytes[sp + 1],
                    ]));
                    let u = Fixed1_3_12::from(i16::from_le_bytes([
                        anim_bytes[sp + 2], anim_bytes[sp + 3],
                    ]));
                    samples.push((v, u));
                }
                Ok(ScaleCurve::Sampled {
                    frame_info,
                    samples_32: None,
                    samples_16: Some(samples),
                })
            }
        }
    }

    pub fn descriptor_size(&self) -> usize {
        match self {
            ScaleCurve::None => 0,
            ScaleCurve::Constant { .. } => 8,
            ScaleCurve::Sampled { .. } => 8,
        }
    }

    pub fn payload_size(&self) -> usize {
        match self {
            ScaleCurve::Sampled { frame_info, samples_32, .. } => {
                frame_info.num_samples() * if samples_32.is_some() { 8 } else { 4 }
            }
            _ => 0,
        }
    }

    pub fn write_descriptor(
        &self,
        buffer: &mut [u8],
        pos: &mut usize,
        curve_offset: u32,
    ) -> Result<(), AppError> {
        match self {
            ScaleCurve::Constant { value, unknown } => {
                buffer[*pos..*pos + 4].copy_from_slice(&value.to_le_bytes());
                buffer[*pos + 4..*pos + 8].copy_from_slice(&unknown.to_le_bytes());
                *pos += 8;
            }
            ScaleCurve::Sampled { frame_info, .. } => {
                frame_info.write_bytes(&mut buffer[*pos..*pos + 4])?;
                buffer[*pos + 4..*pos + 8].copy_from_slice(&curve_offset.to_le_bytes());
                *pos += 8;
            }
            ScaleCurve::None => {}
        }
        Ok(())
    }

    pub fn write_payload(&self, buffer: &mut [u8], mut offset: usize) -> Result<(), AppError> {
        match self {
            ScaleCurve::Sampled { samples_32, samples_16, .. } => {
                if let Some(s32) = samples_32 {
                    for (v, u) in s32 {
                        buffer[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
                        buffer[offset + 4..offset + 8].copy_from_slice(&u.to_le_bytes());
                        offset += 8;
                    }
                } else if let Some(s16) = samples_16 {
                    for (v, u) in s16 {
                        buffer[offset..offset + 2].copy_from_slice(&v.to_le_bytes());
                        buffer[offset + 2..offset + 4].copy_from_slice(&u.to_le_bytes());
                        offset += 4;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
