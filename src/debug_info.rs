#[derive(Debug, Clone)]
pub struct DebugInfo {
    pub offset: u32
}

impl DebugInfo {
    pub fn derive_new_from_offset(&self, additional_offset: u32) -> DebugInfo {
        let offset = self.offset + additional_offset;
        DebugInfo { offset }
    }
}
