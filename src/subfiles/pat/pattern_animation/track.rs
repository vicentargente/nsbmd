use crate::{error::AppError, traits::BinarySerializable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Track {
    num_keyframes: u16,
    flag: u16,
    unknown: u16,
    offset: u16,
}

impl Track {
    pub const SIZE: usize = 8;

    pub fn new(num_keyframes: u16, flag: u16, unknown: u16, offset: u16) -> Self {
        Track {
            num_keyframes,
            flag,
            unknown,
            offset,
        }
    }

    pub fn num_keyframes(&self) -> u16 {
        self.num_keyframes
    }

    pub fn set_num_keyframes(&mut self, num_keyframes: u16) {
        self.num_keyframes = num_keyframes;
    }

    pub fn flag(&self) -> u16 {
        self.flag
    }

    pub fn set_flag(&mut self, flag: u16) {
        self.flag = flag;
    }

    pub fn unknown(&self) -> u16 {
        self.unknown
    }

    pub fn set_unknown(&mut self, unknown: u16) {
        self.unknown = unknown;
    }

    pub fn offset(&self) -> u16 {
        self.offset
    }

    pub fn set_offset(&mut self, offset: u16) {
        self.offset = offset;
    }
}

impl BinarySerializable for Track {
    fn from_bytes(bytes: &[u8]) -> Result<Self, AppError> {
        if bytes.len() < Self::SIZE {
            return Err(AppError::new(
                "Track needs at least 8 bytes to start reading",
            ));
        }

        let num_keyframes = u16::from_le_bytes([bytes[0], bytes[1]]);
        let flag = u16::from_le_bytes([bytes[2], bytes[3]]);
        let unknown = u16::from_le_bytes([bytes[4], bytes[5]]);
        let offset = u16::from_le_bytes([bytes[6], bytes[7]]);

        Ok(Track {
            num_keyframes,
            flag,
            unknown,
            offset,
        })
    }

    fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buffer = vec![0u8; Self::SIZE];
        self.write_bytes(&mut buffer)?;
        Ok(buffer)
    }

    fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < Self::SIZE {
            return Err(AppError::new("Buffer is too small to write Track"));
        }

        buffer[0..2].copy_from_slice(&self.num_keyframes.to_le_bytes());
        buffer[2..4].copy_from_slice(&self.flag.to_le_bytes());
        buffer[4..6].copy_from_slice(&self.unknown.to_le_bytes());
        buffer[6..8].copy_from_slice(&self.offset.to_le_bytes());

        Ok(())
    }

    fn size(&self) -> usize {
        Self::SIZE
    }
}
