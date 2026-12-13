use crate::{error::AppError, traits::BinarySerializable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyframe {
    frame: u16,
    texture_idx: u8,
    palette_idx: u8,
}

impl Keyframe {
    pub const SIZE: usize = 4;

    pub fn new(frame: u16, texture_idx: u8, palette_idx: u8) -> Self {
        Keyframe {
            frame,
            texture_idx,
            palette_idx,
        }
    }

    pub fn frame(&self) -> u16 {
        self.frame
    }

    pub fn set_frame(&mut self, frame: u16) {
        self.frame = frame;
    }

    pub fn texture_idx(&self) -> u8 {
        self.texture_idx
    }

    pub fn set_texture_idx(&mut self, texture_idx: u8) {
        self.texture_idx = texture_idx;
    }

    pub fn palette_idx(&self) -> u8 {
        self.palette_idx
    }

    pub fn set_palette_idx(&mut self, palette_idx: u8) {
        self.palette_idx = palette_idx;
    }
}

impl BinarySerializable for Keyframe {
    fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < Self::SIZE {
            return Err(AppError::new(
                "Keyframe needs at least 4 bytes to start reading",
            ));
        }

        let frame = u16::from_le_bytes([bytes[0], bytes[1]]);
        let texture_idx = bytes[2];
        let palette_idx = bytes[3];

        Ok(Keyframe {
            frame,
            texture_idx,
            palette_idx,
        })
    }

    fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buffer = vec![0u8; Self::SIZE];
        self.write_bytes(&mut buffer)?;
        Ok(buffer)
    }

    fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < Self::SIZE {
            return Err(AppError::new("Buffer is too small to write Keyframe"));
        }

        buffer[0..2].copy_from_slice(&self.frame.to_le_bytes());
        buffer[2] = self.texture_idx;
        buffer[3] = self.palette_idx;

        Ok(())
    }

    fn size(&self) -> usize {
        Self::SIZE
    }
}
