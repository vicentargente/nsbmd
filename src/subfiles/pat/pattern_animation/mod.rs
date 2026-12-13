use crate::{
    data_structures::{name::Name, name_list::NameList},
    debug_info::DebugInfo,
    error::AppError,
    subfiles::pat::pattern_animation::{keyframe::Keyframe, track::Track},
    traits::BinarySerializable,
    util::number::alignment::get_4_byte_alignment,
};

pub mod keyframe;
pub mod track;

#[derive(Debug, Clone)]
pub struct PatternAnimation {
    unknown: [u8; 4],
    num_frames: u16,
    num_texture_names: u8,
    num_palette_names: u8,
    texture_names_off: u16,
    palette_names_off: u16,

    tracks: NameList<Track>,

    // Actual data
    tracks_keyframes: Vec<Vec<Keyframe>>,
    texture_names: Vec<Name>,
    palette_names: Vec<Name>,

    // Sizing (aux)
    filesize: u32,

    // Debug info
    _debug_info: DebugInfo,
}

impl PatternAnimation {
    const HEADER_SIZE: usize = 12;

    pub fn from_bytes_exact(bytes: &[u8], debug_info: DebugInfo) -> Result<PatternAnimation, AppError> {
        if bytes.len() < Self::HEADER_SIZE {
            return Err(AppError::new(
                "PatternAnimation needs at least 12 bytes to start reading",
            ));
        }

        let unknown = [bytes[0], bytes[1], bytes[2], bytes[3]];
        let num_frames = u16::from_le_bytes([bytes[4], bytes[5]]);
        let num_texture_names = bytes[6];
        let num_palette_names = bytes[7];
        let texture_names_off = u16::from_le_bytes([bytes[8], bytes[9]]);
        let palette_names_off = u16::from_le_bytes([bytes[10], bytes[11]]);

        let tracks = NameList::<Track>::from_bytes(&bytes[Self::HEADER_SIZE..])?;

        // Parse keyframes for each track
        let mut tracks_keyframes = Vec::with_capacity(tracks.len());
        for track in tracks.data_iter() {
            let num_keyframes = track.num_keyframes() as usize;
            let start = track.offset() as usize;
            let end = start + num_keyframes * Keyframe::SIZE;

            if num_keyframes > 0 && end > bytes.len() {
                return Err(AppError::new(&format!(
                    "PatternAnimation track keyframes out of bounds (start: {}, count: {}, buffer len: {})",
                    start,
                    num_keyframes,
                    bytes.len()
                )));
            }

            let mut keyframes = Vec::with_capacity(num_keyframes);
            for i in 0..num_keyframes {
                let off = start + i * Keyframe::SIZE;
                keyframes.push(Keyframe::from_bytes(&bytes[off..off + Keyframe::SIZE])?);
            }
            tracks_keyframes.push(keyframes);
        }

        // Parse texture names
        let mut texture_names = Vec::with_capacity(num_texture_names as usize);
        if num_texture_names > 0 {
            let start = texture_names_off as usize;
            let end = start + num_texture_names as usize * Name::SIZE;
            if end > bytes.len() {
                return Err(AppError::new(&format!(
                    "PatternAnimation texture names out of bounds (start: {}, count: {}, buffer len: {})",
                    start,
                    num_texture_names,
                    bytes.len()
                )));
            }

            for i in 0..num_texture_names as usize {
                let off = start + i * Name::SIZE;
                texture_names.push(Name::from_bytes(&bytes[off..off + Name::SIZE])?);
            }
        }

        // Parse palette names
        let mut palette_names = Vec::with_capacity(num_palette_names as usize);
        if num_palette_names > 0 {
            let start = palette_names_off as usize;
            let end = start + num_palette_names as usize * Name::SIZE;
            if end > bytes.len() {
                return Err(AppError::new(&format!(
                    "PatternAnimation palette names out of bounds (start: {}, count: {}, buffer len: {})",
                    start,
                    num_palette_names,
                    bytes.len()
                )));
            }

            for i in 0..num_palette_names as usize {
                let off = start + i * Name::SIZE;
                palette_names.push(Name::from_bytes(&bytes[off..off + Name::SIZE])?);
            }
        }

        Ok(PatternAnimation {
            unknown,
            num_frames,
            num_texture_names,
            num_palette_names,
            texture_names_off,
            palette_names_off,
            tracks,
            tracks_keyframes,
            texture_names,
            palette_names,
            filesize: bytes.len() as u32,
            _debug_info: debug_info,
        })
    }

    pub fn rebase(&mut self) {
        if self.tracks.len() != self.tracks_keyframes.len() {
            panic!("Unexpected mismatch between tracks header and tracks keyframes");
        }

        self.tracks.rebase();

        let mut current_offset = Self::HEADER_SIZE + self.tracks.size();

        // 1. Place Keyframe arrays for each track
        for (track, keyframes) in self.tracks.data_iter_mut().zip(self.tracks_keyframes.iter()) {
            current_offset = get_4_byte_alignment(current_offset);
            track.set_num_keyframes(keyframes.len() as u16);
            track.set_offset(current_offset as u16);
            current_offset += keyframes.len() * Keyframe::SIZE;
        }

        // 2. Place TextureNames
        current_offset = get_4_byte_alignment(current_offset);
        self.num_texture_names = self.texture_names.len() as u8;
        self.texture_names_off = current_offset as u16;
        current_offset += self.texture_names.len() * Name::SIZE;

        // 3. Place PaletteNames
        current_offset = get_4_byte_alignment(current_offset);
        self.num_palette_names = self.palette_names.len() as u8;
        self.palette_names_off = current_offset as u16;
        current_offset += self.palette_names.len() * Name::SIZE;

        self.filesize = get_4_byte_alignment(current_offset) as u32;
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new(
                "Buffer is too small to write PatternAnimation",
            ));
        }

        buffer[0..4].copy_from_slice(&self.unknown);
        buffer[4..6].copy_from_slice(&self.num_frames.to_le_bytes());
        buffer[6] = self.num_texture_names;
        buffer[7] = self.num_palette_names;
        buffer[8..10].copy_from_slice(&self.texture_names_off.to_le_bytes());
        buffer[10..12].copy_from_slice(&self.palette_names_off.to_le_bytes());

        self.tracks.write_bytes(&mut buffer[Self::HEADER_SIZE..])?;

        // Write Keyframes for each track
        for (track, keyframes) in self.tracks.data_iter().zip(self.tracks_keyframes.iter()) {
            let base_off = track.offset() as usize;
            let end_off = base_off + keyframes.len() * Keyframe::SIZE;
            if !keyframes.is_empty() && end_off > buffer.len() {
                return Err(AppError::new(
                    "Buffer is too small to write PatternAnimation keyframes (did you forget to call rebase()?)",
                ));
            }

            for (i, keyframe) in keyframes.iter().enumerate() {
                let off = base_off + i * Keyframe::SIZE;
                keyframe.write_bytes(&mut buffer[off..off + Keyframe::SIZE])?;
            }
        }

        // Write TextureNames
        if !self.texture_names.is_empty() {
            let base_off = self.texture_names_off as usize;
            let end_off = base_off + self.texture_names.len() * Name::SIZE;
            if end_off > buffer.len() {
                return Err(AppError::new(
                    "Buffer is too small to write PatternAnimation texture names (did you forget to call rebase()?)",
                ));
            }

            for (i, name) in self.texture_names.iter().enumerate() {
                let off = base_off + i * Name::SIZE;
                name.write_bytes(&mut buffer[off..off + Name::SIZE])?;
            }
        }

        // Write PaletteNames
        if !self.palette_names.is_empty() {
            let base_off = self.palette_names_off as usize;
            let end_off = base_off + self.palette_names.len() * Name::SIZE;
            if end_off > buffer.len() {
                return Err(AppError::new(
                    "Buffer is too small to write PatternAnimation palette names (did you forget to call rebase()?)",
                ));
            }

            for (i, name) in self.palette_names.iter().enumerate() {
                let off = base_off + i * Name::SIZE;
                name.write_bytes(&mut buffer[off..off + Name::SIZE])?;
            }
        }

        Ok(())
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut bytes = vec![0u8; self.size()];
        self.write_bytes(&mut bytes)?;
        Ok(bytes)
    }

    pub fn size(&self) -> usize {
        self.filesize as usize
    }

    // Header accessors
    pub fn unknown(&self) -> [u8; 4] {
        self.unknown
    }

    pub fn set_unknown(&mut self, unknown: [u8; 4]) {
        self.unknown = unknown;
    }

    pub fn num_frames(&self) -> u16 {
        self.num_frames
    }

    pub fn set_num_frames(&mut self, num_frames: u16) {
        self.num_frames = num_frames;
    }

    pub fn num_texture_names(&self) -> u8 {
        self.num_texture_names
    }

    pub fn num_palette_names(&self) -> u8 {
        self.num_palette_names
    }

    pub fn texture_names_off(&self) -> u16 {
        self.texture_names_off
    }

    pub fn palette_names_off(&self) -> u16 {
        self.palette_names_off
    }

    // Track and Keyframe accessors
    pub fn num_tracks(&self) -> usize {
        self.tracks.len()
    }

    pub fn get_track(&self, index: usize) -> Option<&Track> {
        self.tracks.get(index)
    }

    pub fn get_track_mut(&mut self, index: usize) -> Option<&mut Track> {
        self.tracks.get_mut(index)
    }

    pub fn get_track_name(&self, index: usize) -> Option<&Name> {
        self.tracks.get_name(index)
    }

    pub fn get_track_name_mut(&mut self, index: usize) -> Option<&mut Name> {
        self.tracks.get_name_mut(index)
    }

    pub fn tracks_iter(&self) -> impl Iterator<Item = &Track> {
        self.tracks.data_iter()
    }

    pub fn track_names_iter(&self) -> impl Iterator<Item = &Name> {
        self.tracks.names_iter()
    }

    pub fn get_track_keyframes(&self, index: usize) -> Option<&[Keyframe]> {
        self.tracks_keyframes.get(index).map(|v| v.as_slice())
    }

    pub fn get_track_keyframes_mut(&mut self, index: usize) -> Option<&mut Vec<Keyframe>> {
        self.tracks_keyframes.get_mut(index)
    }

    pub fn tracks_keyframes(&self) -> &[Vec<Keyframe>] {
        &self.tracks_keyframes
    }

    pub fn tracks_keyframes_mut(&mut self) -> &mut Vec<Vec<Keyframe>> {
        &mut self.tracks_keyframes
    }

    // Texture and Palette name accessors
    pub fn texture_names(&self) -> &[Name] {
        &self.texture_names
    }

    pub fn texture_names_mut(&mut self) -> &mut Vec<Name> {
        &mut self.texture_names
    }

    pub fn palette_names(&self) -> &[Name] {
        &self.palette_names
    }

    pub fn palette_names_mut(&mut self) -> &mut Vec<Name> {
        &mut self.palette_names
    }

    /// Returns the active keyframe for the given track at `frame`.
    /// Keyframes are assumed to be sorted by frame; the active keyframe is the
    /// last one with `kf.frame() <= frame`.
    pub fn keyframe_at_frame(&self, track_index: usize, frame: u16) -> Option<&Keyframe> {
        let keyframes = self.tracks_keyframes.get(track_index)?;
        let idx = keyframes.partition_point(|kf| kf.frame() <= frame);
        if idx == 0 {
            None
        } else {
            Some(&keyframes[idx - 1])
        }
    }

    /// Evaluates the texture and palette `Name`s active for `track_index` at `frame`.
    pub fn evaluate_track(&self, track_index: usize, frame: u16) -> Option<(Option<&Name>, Option<&Name>)> {
        let kf = self.keyframe_at_frame(track_index, frame)?;
        let tex_name = self.texture_names.get(kf.texture_idx() as usize);
        let pal_name = self.palette_names.get(kf.palette_idx() as usize);
        Some((tex_name, pal_name))
    }
}
