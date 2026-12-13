use crate::{
    data_structures::{name::Name, name_list::NameList},
    debug_info::DebugInfo,
    error::AppError,
    subfiles::srt::material_animation::track::{EvaluatedSrt, MaterialTrack, TrackDescriptor},
    util::number::alignment::get_4_byte_alignment,
};

pub mod channel;
pub mod track;

/// Texture matrix calculation mode (`NNSG3dTexMtxMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexMtxMode {
    Maya = 0,
    Si3d = 1,
    Max3ds = 2,
    Xsi = 3,
}

impl TexMtxMode {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(TexMtxMode::Maya),
            1 => Some(TexMtxMode::Si3d),
            2 => Some(TexMtxMode::Max3ds),
            3 => Some(TexMtxMode::Xsi),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MaterialAnimation {
    stamp: [u8; 4], // Typically b"M\0AT"
    num_frames: u16,
    flag: u8,
    tex_mtx_mode: u8,

    tracks: NameList<TrackDescriptor>,

    // Actual decoded track data
    tracks_data: Vec<MaterialTrack>,

    // Sizing (aux)
    filesize: u32,

    // Debug info
    _debug_info: DebugInfo,
}

impl MaterialAnimation {
    const HEADER_SIZE: usize = 8;

    pub fn from_bytes_exact(
        bytes: &[u8],
        debug_info: DebugInfo,
    ) -> Result<MaterialAnimation, AppError> {
        if bytes.len() < Self::HEADER_SIZE {
            return Err(AppError::new(
                "MaterialAnimation needs at least 8 bytes to start reading",
            ));
        }

        let stamp = [bytes[0], bytes[1], bytes[2], bytes[3]];
        let num_frames = u16::from_le_bytes([bytes[4], bytes[5]]);
        let flag = bytes[6];
        let tex_mtx_mode = bytes[7];

        let tracks = NameList::<TrackDescriptor>::from_bytes(&bytes[Self::HEADER_SIZE..])?;

        let mut tracks_data = Vec::with_capacity(tracks.len());
        for desc in tracks.data_iter() {
            let track = MaterialTrack::from_descriptor(desc, num_frames, bytes)?;
            tracks_data.push(track);
        }

        Ok(MaterialAnimation {
            stamp,
            num_frames,
            flag,
            tex_mtx_mode,
            tracks,
            tracks_data,
            filesize: bytes.len() as u32,
            _debug_info: debug_info,
        })
    }

    pub fn rebase(&mut self) {
        if self.tracks.len() != self.tracks_data.len() {
            panic!("Unexpected mismatch between tracks header and tracks data");
        }

        self.tracks.rebase();

        let mut current_offset = Self::HEADER_SIZE + self.tracks.size();

        for (desc, track) in self.tracks.data_iter_mut().zip(self.tracks_data.iter()) {
            // 1. scale_s
            if track.scale_s.is_const() {
                desc.scale_s = track.scale_s.to_descriptor(0);
            } else {
                current_offset = get_4_byte_alignment(current_offset);
                desc.scale_s = track.scale_s.to_descriptor(current_offset as u32);
                current_offset += track.scale_s.payload_size();
            }

            // 2. scale_t
            if track.scale_t.is_const() {
                desc.scale_t = track.scale_t.to_descriptor(0);
            } else {
                current_offset = get_4_byte_alignment(current_offset);
                desc.scale_t = track.scale_t.to_descriptor(current_offset as u32);
                current_offset += track.scale_t.payload_size();
            }

            // 3. rotation
            if track.rotation.is_const() {
                desc.rotation = track.rotation.to_descriptor(0);
            } else {
                current_offset = get_4_byte_alignment(current_offset);
                desc.rotation = track.rotation.to_descriptor(current_offset as u32);
                current_offset += track.rotation.payload_size();
            }

            // 4. translation_s
            if track.translation_s.is_const() {
                desc.translation_s = track.translation_s.to_descriptor(0);
            } else {
                current_offset = get_4_byte_alignment(current_offset);
                desc.translation_s = track.translation_s.to_descriptor(current_offset as u32);
                current_offset += track.translation_s.payload_size();
            }

            // 5. translation_t
            if track.translation_t.is_const() {
                desc.translation_t = track.translation_t.to_descriptor(0);
            } else {
                current_offset = get_4_byte_alignment(current_offset);
                desc.translation_t = track.translation_t.to_descriptor(current_offset as u32);
                current_offset += track.translation_t.payload_size();
            }
        }

        self.filesize = get_4_byte_alignment(current_offset) as u32;
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new(
                "Buffer is too small to write MaterialAnimation",
            ));
        }

        buffer[0..4].copy_from_slice(&self.stamp);
        buffer[4..6].copy_from_slice(&self.num_frames.to_le_bytes());
        buffer[6] = self.flag;
        buffer[7] = self.tex_mtx_mode;

        self.tracks.write_bytes(&mut buffer[Self::HEADER_SIZE..])?;

        // Write sampled channel payloads at their descriptor offsets
        for (desc, track) in self.tracks.data_iter().zip(self.tracks_data.iter()) {
            if !desc.scale_s.info.is_const {
                track
                    .scale_s
                    .write_payload(buffer, desc.scale_s.value_or_offset as usize)?;
            }
            if !desc.scale_t.info.is_const {
                track
                    .scale_t
                    .write_payload(buffer, desc.scale_t.value_or_offset as usize)?;
            }
            if !desc.rotation.info.is_const {
                track
                    .rotation
                    .write_payload(buffer, desc.rotation.value_or_offset as usize)?;
            }
            if !desc.translation_s.info.is_const {
                track
                    .translation_s
                    .write_payload(buffer, desc.translation_s.value_or_offset as usize)?;
            }
            if !desc.translation_t.info.is_const {
                track
                    .translation_t
                    .write_payload(buffer, desc.translation_t.value_or_offset as usize)?;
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
    pub fn stamp(&self) -> [u8; 4] {
        self.stamp
    }

    pub fn set_stamp(&mut self, stamp: [u8; 4]) {
        self.stamp = stamp;
    }

    pub fn num_frames(&self) -> u16 {
        self.num_frames
    }

    pub fn set_num_frames(&mut self, num_frames: u16) {
        self.num_frames = num_frames;
    }

    pub fn flag(&self) -> u8 {
        self.flag
    }

    pub fn set_flag(&mut self, flag: u8) {
        self.flag = flag;
    }

    pub fn tex_mtx_mode(&self) -> u8 {
        self.tex_mtx_mode
    }

    pub fn tex_mtx_mode_enum(&self) -> Option<TexMtxMode> {
        TexMtxMode::from_u8(self.tex_mtx_mode)
    }

    pub fn set_tex_mtx_mode(&mut self, tex_mtx_mode: u8) {
        self.tex_mtx_mode = tex_mtx_mode;
    }

    // Track accessors
    pub fn num_tracks(&self) -> usize {
        self.tracks_data.len()
    }

    pub fn get_track(&self, index: usize) -> Option<&MaterialTrack> {
        self.tracks_data.get(index)
    }

    pub fn get_track_mut(&mut self, index: usize) -> Option<&mut MaterialTrack> {
        self.tracks_data.get_mut(index)
    }

    pub fn get_track_descriptor(&self, index: usize) -> Option<&TrackDescriptor> {
        self.tracks.get(index)
    }

    pub fn get_track_name(&self, index: usize) -> Option<&Name> {
        self.tracks.get_name(index)
    }

    pub fn get_track_name_mut(&mut self, index: usize) -> Option<&mut Name> {
        self.tracks.get_name_mut(index)
    }

    pub fn tracks(&self) -> &[MaterialTrack] {
        &self.tracks_data
    }

    pub fn tracks_mut(&mut self) -> &mut Vec<MaterialTrack> {
        &mut self.tracks_data
    }

    pub fn track_names_iter(&self) -> impl Iterator<Item = &Name> {
        self.tracks.names_iter()
    }

    pub fn evaluate_track(&self, track_index: usize, frame: u16) -> Option<EvaluatedSrt> {
        self.tracks_data.get(track_index)?.evaluate(frame)
    }
}
