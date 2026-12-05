use crate::{
    debug_info::DebugInfo,
    error::AppError,
    util::{
        math::matrix::Matrix,
        number::fixed_point::fixed_1_3_12::Fixed1_3_12,
    },
};

#[derive(Debug, Clone)]
pub struct PivotMatrix {
    flags: PivotMatrixFlags,
    a: Fixed1_3_12,
    b: Fixed1_3_12,

    // Debug info
    _debug_info: DebugInfo,
}

impl PivotMatrix {
    pub const SIZE: usize = 6; // 48 bits

    pub fn new(flags: u16, a: Fixed1_3_12, b: Fixed1_3_12, debug_info: DebugInfo) -> PivotMatrix {
        PivotMatrix {
            flags: PivotMatrixFlags::from_u16(flags),
            a,
            b,
            _debug_info: debug_info,
        }
    }

    pub fn from_bytes(bytes: &[u8], debug_info: DebugInfo) -> Result<PivotMatrix, AppError> {
        if bytes.len() < PivotMatrix::SIZE {
            return Err(AppError::new("Pivot matrix needs at least 6 bytes to start reading"));
        }

        let flags = PivotMatrixFlags::from_u16(u16::from_le_bytes([bytes[0], bytes[1]]));
        let a = Fixed1_3_12::from(i16::from_le_bytes([bytes[2], bytes[3]]));
        let b = Fixed1_3_12::from(i16::from_le_bytes([bytes[4], bytes[5]]));

        Ok(PivotMatrix {
            flags,
            a,
            b,
            _debug_info: debug_info,
        })
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < PivotMatrix::SIZE {
            return Err(AppError::new("Buffer too small to write PivotMatrix"));
        }

        buffer[0..2].copy_from_slice(&self.flags.flags.to_le_bytes());
        buffer[2..4].copy_from_slice(&self.a.to_le_bytes());
        buffer[4..6].copy_from_slice(&self.b.to_le_bytes());

        Ok(())
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buffer = vec![0u8; PivotMatrix::SIZE];
        self.write_bytes(&mut buffer)?;
        Ok(buffer)
    }

    pub fn flags(&self) -> &PivotMatrixFlags {
        &self.flags
    }

    pub fn a(&self) -> Fixed1_3_12 {
        self.a
    }

    pub fn b(&self) -> Fixed1_3_12 {
        self.b
    }

    pub fn set_a(&mut self, a: Fixed1_3_12) {
        self.a = a;
    }

    pub fn set_b(&mut self, b: Fixed1_3_12) {
        self.b = b;
    }

    pub fn to_matrix(&self) -> Result<Matrix, AppError> {
        let o = if self.flags.neg_one() { -1.0 } else { 1.0 };
        let c = if self.flags.neg_c() { -self.b.to_f32() } else { self.b.to_f32() };
        let d = if self.flags.neg_d() { -self.a.to_f32() } else { self.a.to_f32() };
        let a = self.a.to_f32();
        let b = self.b.to_f32();

        let data = match self.flags.form() {
            0 => vec![ o, 0.0, 0.0,  0.0,  a,   b,   0.0,  c,   d  ],
            1 => vec![0.0,  o, 0.0,   a,  0.0,  b,    c,  0.0,  d  ],
            2 => vec![0.0, 0.0,  o,   a,   b,  0.0,   c,   d,  0.0 ],
            3 => vec![0.0,  a,   b,   o,  0.0, 0.0,  0.0,  c,   d  ],
            4 => vec![ a,  0.0,  b,  0.0,  o,  0.0,   c,  0.0,  d  ],
            5 => vec![ a,   b,  0.0, 0.0, 0.0,  o,    c,   d,  0.0 ],
            6 => vec![0.0,  a,   b,  0.0,  c,   d,    o,  0.0, 0.0 ],
            7 => vec![ a,  0.0,  b,   c,  0.0,  d,   0.0,  o,  0.0 ],
            8 => vec![ a,   b,  0.0,  c,   d,  0.0,  0.0, 0.0,  o  ],
            _ => vec![
                -a, 0.0, 0.0,
                0.0, 0.0, 0.0,
                0.0, 0.0, 0.0,
            ],
        };

        Matrix::new(3, 3, data)
    }
}

#[derive(Debug, Clone)]
pub struct PivotMatrixFlags {
    pub flags: u16,
}

impl PivotMatrixFlags {
    pub fn from_u16(flags: u16) -> PivotMatrixFlags {
        PivotMatrixFlags { flags }
    }

    pub fn form(&self) -> u8 {
        (self.flags & 0x0F) as u8
    }

    pub fn neg_one(&self) -> bool {
        (self.flags & 0x10) != 0
    }

    pub fn neg_c(&self) -> bool {
        (self.flags & 0x20) != 0
    }

    pub fn neg_d(&self) -> bool {
        (self.flags & 0x40) != 0
    }
}
