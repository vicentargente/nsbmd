use crate::{
    debug_info::DebugInfo,
    error::AppError,
    util::math::matrix::Matrix,
};

#[derive(Debug, Clone)]
pub struct BasisMatrix {
    xs: [u16; 5],

    // Debug info
    _debug_info: DebugInfo,
}

impl BasisMatrix {
    pub const SIZE: usize = 5 * size_of::<u16>(); // 10 bytes

    pub fn new(xs: [u16; 5], debug_info: DebugInfo) -> BasisMatrix {
        BasisMatrix {
            xs,
            _debug_info: debug_info,
        }
    }

    pub fn from_bytes(bytes: &[u8], debug_info: DebugInfo) -> Result<BasisMatrix, AppError> {
        if bytes.len() < BasisMatrix::SIZE {
            return Err(AppError::new("Basis matrix needs at least 10 bytes to start reading"));
        }

        let xs = [
            u16::from_le_bytes([bytes[0], bytes[1]]),
            u16::from_le_bytes([bytes[2], bytes[3]]),
            u16::from_le_bytes([bytes[4], bytes[5]]),
            u16::from_le_bytes([bytes[6], bytes[7]]),
            u16::from_le_bytes([bytes[8], bytes[9]]),
        ];

        Ok(BasisMatrix { xs, _debug_info: debug_info })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < BasisMatrix::SIZE {
            return Err(AppError::new("Buffer too small to write BasisMatrix"));
        }

        for (i, &x) in self.xs.iter().enumerate() {
            let p = i * 2;
            buffer[p..p + 2].copy_from_slice(&x.to_le_bytes());
        }

        Ok(())
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buffer = vec![0u8; BasisMatrix::SIZE];
        self.write_bytes(&mut buffer)?;
        Ok(buffer)
    }

    pub fn xs(&self) -> &[u16; 5] {
        &self.xs
    }

    pub fn xs_mut(&mut self) -> &mut [u16; 5] {
        &mut self.xs
    }

    pub fn to_matrix(&self) -> Result<Matrix, AppError> {
        let input = [self.xs[4], self.xs[0], self.xs[1], self.xs[2], self.xs[3]];
        let mut out = [0u16; 6];

        for i in 0..5 {
            out[i] = (input[i] >> 3) & 0x1FFF;
            out[5] = (out[5] << 3) | (input[i] & 0x07);
        }

        let fix13_to_f32 = |val: u16| -> f32 {
            let signed = if (val & 0x1000) != 0 {
                (val as i32) - 0x2000
            } else {
                val as i32
            };
            signed as f32 / 4096.0
        };

        let a = [fix13_to_f32(out[1]), fix13_to_f32(out[2]), fix13_to_f32(out[3])];
        let b = [fix13_to_f32(out[4]), fix13_to_f32(out[0]), fix13_to_f32(out[5])];
        let c = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];

        let data = vec![
            a[0], b[0], c[0],
            a[1], b[1], c[1],
            a[2], b[2], c[2],
        ];

        Matrix::new(3, 3, data)
    }
}
