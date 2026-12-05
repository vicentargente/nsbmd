use crate::{
    debug_info::DebugInfo,
    error::AppError,
    subfiles::jnt::animation::{
        basis_matrix::BasisMatrix,
        curve::{RotationCurve, ScaleCurve, TranslationCurve},
        pivot_matrix::PivotMatrix,
        track::{AnimationTrack, TrackCurveOffsets},
    },
    util::number::alignment::get_4_byte_alignment,
};

pub mod basis_matrix;
pub mod curve;
pub mod pivot_matrix;
pub mod track;

#[derive(Debug, Clone)]
pub struct Animation {
    stamp: [u8; 4],
    num_frames: u16,
    unknown: u32,
    pivot_matrices_offset: u32,
    basis_matrices_offset: u32,
    track_offsets: Vec<u16>,

    // Actual animation data
    tracks: Vec<AnimationTrack>,
    pivot_matrices: Vec<PivotMatrix>,
    basis_matrices: Vec<BasisMatrix>,

    // Sizing (aux)
    filesize: u32,

    // Debug info
    _debug_info: DebugInfo,
}

impl Animation {
    // We need the exact amount of bytes corresponding to this animation. Otherwise, correct behavior is not guaranteed.
    pub fn from_bytes_exact(bytes: &[u8], debug_info: DebugInfo) -> Result<Animation, AppError> {
        if bytes.len() < 20 {
            return Err(AppError::new("Animation needs at least 20 bytes to start reading"));
        }

        let stamp = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if &stamp != b"J\0AC" {
            return Err(AppError::new("Invalid stamp for Joint Animation (expected J\\0AC)"));
        }

        let num_frames = u16::from_le_bytes([bytes[4], bytes[5]]);
        let num_tracks = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        let unknown = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let pivot_matrices_offset = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let basis_matrices_offset = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);

        if bytes.len() < 20 + num_tracks * 2 {
            return Err(AppError::new(&format!(
                "Animation buffer too small for {} track offsets",
                num_tracks
            )));
        }

        let mut track_offsets = Vec::with_capacity(num_tracks);
        for i in 0..num_tracks {
            let offset = 20 + i * 2;
            let track_offset = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
            track_offsets.push(track_offset);
        }

        // Parse tracks & collect sampled curve offsets
        let mut tracks = Vec::with_capacity(num_tracks);
        let mut sampled_curve_offsets = Vec::new();
        for &toff in &track_offsets {
            let track = AnimationTrack::from_bytes(toff as usize, bytes, &mut sampled_curve_offsets)?;
            tracks.push(track);
        }

        // Parse Pivot Matrices
        let pivot_end = basis_matrices_offset as usize;
        if pivot_end < pivot_matrices_offset as usize {
            return Err(AppError::new("Basis matrices offset is before pivot matrices offset"));
        }
        let num_pivots = (pivot_end - pivot_matrices_offset as usize) / PivotMatrix::SIZE;
        let mut pivot_matrices = Vec::with_capacity(num_pivots);
        for i in 0..num_pivots {
            let off = pivot_matrices_offset as usize + i * PivotMatrix::SIZE;
            pivot_matrices.push(PivotMatrix::from_bytes(
                &bytes[off..off + PivotMatrix::SIZE],
                debug_info.derive_new_from_offset(off as u32),
            )?);
        }

        // Parse Basis Matrices (boundary is the min sampled curve offset, or EOF if no sampled curves)
        let basis_end = sampled_curve_offsets.into_iter().min().unwrap_or(bytes.len());
        if basis_end < basis_matrices_offset as usize {
            return Err(AppError::new("Sampled curves offset is before basis matrices offset"));
        }
        let num_basis = (basis_end - basis_matrices_offset as usize) / BasisMatrix::SIZE;
        let mut basis_matrices = Vec::with_capacity(num_basis);
        for i in 0..num_basis {
            let off = basis_matrices_offset as usize + i * BasisMatrix::SIZE;
            basis_matrices.push(BasisMatrix::from_bytes(
                &bytes[off..off + BasisMatrix::SIZE],
                debug_info.derive_new_from_offset(off as u32),
            )?);
        }

        Ok(Animation {
            stamp,
            num_frames,
            unknown,
            tracks,
            pivot_matrices,
            basis_matrices,
            pivot_matrices_offset,
            basis_matrices_offset,
            track_offsets,
            filesize: bytes.len() as u32,
            _debug_info: debug_info,
        })
    }

    pub fn size(&self) -> usize {
        self.filesize as usize
    }

    pub fn plan_curve_payloads(&self, start_offset: usize) -> (Vec<TrackCurveOffsets>, usize) {
        let mut offsets = vec![TrackCurveOffsets::default(); self.tracks.len()];
        let mut cur_offset = get_4_byte_alignment(start_offset);

        // 1. All Rotations (16-bit)
        for (i, track) in self.tracks.iter().enumerate() {
            if let RotationCurve::Sampled { .. } = &track.rotation {
                cur_offset = get_4_byte_alignment(cur_offset);
                offsets[i].rot = cur_offset as u32;
                cur_offset += track.rotation.payload_size();
            }
        }

        // 2. All 16-bit Scales (dw != 0)
        for (i, track) in self.tracks.iter().enumerate() {
            let sx_is_16 = matches!(&track.scale_x, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0);
            let sy_is_16 = matches!(&track.scale_y, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0);
            let sz_is_16 = matches!(&track.scale_z, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0);

            if sx_is_16 && track.scale_x == track.scale_y && track.scale_x == track.scale_z {
                cur_offset = get_4_byte_alignment(cur_offset);
                let shared_off = cur_offset as u32;
                offsets[i].scale_x = shared_off;
                offsets[i].scale_y = shared_off;
                offsets[i].scale_z = shared_off;
                cur_offset += track.scale_x.payload_size();
            } else {
                if sx_is_16 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_x = cur_offset as u32;
                    cur_offset += track.scale_x.payload_size();
                }
                if sy_is_16 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_y = cur_offset as u32;
                    cur_offset += track.scale_y.payload_size();
                }
                if sz_is_16 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_z = cur_offset as u32;
                    cur_offset += track.scale_z.payload_size();
                }
            }
        }

        // 3. All 16-bit Translations (dw != 0)
        for (i, track) in self.tracks.iter().enumerate() {
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_x {
                if frame_info.data_width != 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_x = cur_offset as u32;
                    cur_offset += track.translation_x.payload_size();
                }
            }
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_y {
                if frame_info.data_width != 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_y = cur_offset as u32;
                    cur_offset += track.translation_y.payload_size();
                }
            }
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_z {
                if frame_info.data_width != 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_z = cur_offset as u32;
                    cur_offset += track.translation_z.payload_size();
                }
            }
        }

        // 4. All 32-bit Scales (dw == 0)
        for (i, track) in self.tracks.iter().enumerate() {
            let sx_is_32 = matches!(&track.scale_x, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0);
            let sy_is_32 = matches!(&track.scale_y, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0);
            let sz_is_32 = matches!(&track.scale_z, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0);

            if sx_is_32 && track.scale_x == track.scale_y && track.scale_x == track.scale_z {
                cur_offset = get_4_byte_alignment(cur_offset);
                let shared_off = cur_offset as u32;
                offsets[i].scale_x = shared_off;
                offsets[i].scale_y = shared_off;
                offsets[i].scale_z = shared_off;
                cur_offset += track.scale_x.payload_size();
            } else {
                if sx_is_32 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_x = cur_offset as u32;
                    cur_offset += track.scale_x.payload_size();
                }
                if sy_is_32 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_y = cur_offset as u32;
                    cur_offset += track.scale_y.payload_size();
                }
                if sz_is_32 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].scale_z = cur_offset as u32;
                    cur_offset += track.scale_z.payload_size();
                }
            }
        }

        // 5. All 32-bit Translations (dw == 0)
        for (i, track) in self.tracks.iter().enumerate() {
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_x {
                if frame_info.data_width == 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_x = cur_offset as u32;
                    cur_offset += track.translation_x.payload_size();
                }
            }
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_y {
                if frame_info.data_width == 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_y = cur_offset as u32;
                    cur_offset += track.translation_y.payload_size();
                }
            }
            if let TranslationCurve::Sampled { frame_info, .. } = &track.translation_z {
                if frame_info.data_width == 0 {
                    cur_offset = get_4_byte_alignment(cur_offset);
                    offsets[i].trans_z = cur_offset as u32;
                    cur_offset += track.translation_z.payload_size();
                }
            }
        }

        (offsets, cur_offset)
    }

    pub fn write_curve_payloads(
        &self,
        buffer: &mut [u8],
        offsets: &[TrackCurveOffsets],
    ) -> Result<(), AppError> {
        // 1. All Rotations
        for (i, track) in self.tracks.iter().enumerate() {
            if offsets[i].rot != 0 {
                track.rotation.write_payload(buffer, offsets[i].rot as usize)?;
            }
        }

        // 2. All 16-bit Scales
        for (i, track) in self.tracks.iter().enumerate() {
            if offsets[i].scale_x != 0 && matches!(&track.scale_x, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.scale_x.write_payload(buffer, offsets[i].scale_x as usize)?;
            }
            if offsets[i].scale_y != 0 && offsets[i].scale_y != offsets[i].scale_x && matches!(&track.scale_y, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.scale_y.write_payload(buffer, offsets[i].scale_y as usize)?;
            }
            if offsets[i].scale_z != 0 && offsets[i].scale_z != offsets[i].scale_x && matches!(&track.scale_z, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.scale_z.write_payload(buffer, offsets[i].scale_z as usize)?;
            }
        }

        // 3. All 16-bit Translations
        for (i, track) in self.tracks.iter().enumerate() {
            if offsets[i].trans_x != 0 && matches!(&track.translation_x, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.translation_x.write_payload(buffer, offsets[i].trans_x as usize)?;
            }
            if offsets[i].trans_y != 0 && matches!(&track.translation_y, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.translation_y.write_payload(buffer, offsets[i].trans_y as usize)?;
            }
            if offsets[i].trans_z != 0 && matches!(&track.translation_z, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width != 0) {
                track.translation_z.write_payload(buffer, offsets[i].trans_z as usize)?;
            }
        }

        // 4. All 32-bit Scales
        for (i, track) in self.tracks.iter().enumerate() {
            if offsets[i].scale_x != 0 && matches!(&track.scale_x, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.scale_x.write_payload(buffer, offsets[i].scale_x as usize)?;
            }
            if offsets[i].scale_y != 0 && offsets[i].scale_y != offsets[i].scale_x && matches!(&track.scale_y, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.scale_y.write_payload(buffer, offsets[i].scale_y as usize)?;
            }
            if offsets[i].scale_z != 0 && offsets[i].scale_z != offsets[i].scale_x && matches!(&track.scale_z, ScaleCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.scale_z.write_payload(buffer, offsets[i].scale_z as usize)?;
            }
        }

        // 5. All 32-bit Translations
        for (i, track) in self.tracks.iter().enumerate() {
            if offsets[i].trans_x != 0 && matches!(&track.translation_x, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.translation_x.write_payload(buffer, offsets[i].trans_x as usize)?;
            }
            if offsets[i].trans_y != 0 && matches!(&track.translation_y, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.translation_y.write_payload(buffer, offsets[i].trans_y as usize)?;
            }
            if offsets[i].trans_z != 0 && matches!(&track.translation_z, TranslationCurve::Sampled { frame_info, .. } if frame_info.data_width == 0) {
                track.translation_z.write_payload(buffer, offsets[i].trans_z as usize)?;
            }
        }

        Ok(())
    }

    pub fn rebase(&mut self) {
        let num_tracks = self.tracks.len();
        let header_end = 20 + num_tracks * 2;
        let mut current_offset = get_4_byte_alignment(header_end);

        // 1. Calculate Track Offsets
        self.track_offsets.clear();
        for track in &self.tracks {
            self.track_offsets.push(current_offset as u16);
            current_offset += track.descriptor_size();
        }

        // 2. Place Pivot Matrices Table
        current_offset = get_4_byte_alignment(current_offset);
        self.pivot_matrices_offset = current_offset as u32;
        current_offset += self.pivot_matrices.len() * PivotMatrix::SIZE;

        // 3. Place Basis Matrices Table
        current_offset = get_4_byte_alignment(current_offset);
        self.basis_matrices_offset = current_offset as u32;
        current_offset += self.basis_matrices.len() * BasisMatrix::SIZE;

        // 4. Place Sampled Curves Pool
        let pool_start = get_4_byte_alignment(current_offset);
        let (_, pool_end) = self.plan_curve_payloads(pool_start);

        self.filesize = pool_end as u32;
    }

    pub fn write_bytes(&self, buffer: &mut [u8]) -> Result<(), AppError> {
        if buffer.len() < self.filesize as usize {
            return Err(AppError::new("Buffer too small to write Animation"));
        }

        buffer[0..4].copy_from_slice(&self.stamp);
        buffer[4..6].copy_from_slice(&self.num_frames.to_le_bytes());
        buffer[6..8].copy_from_slice(&(self.tracks.len() as u16).to_le_bytes());
        buffer[8..12].copy_from_slice(&self.unknown.to_le_bytes());
        buffer[12..16].copy_from_slice(&self.pivot_matrices_offset.to_le_bytes());
        buffer[16..20].copy_from_slice(&self.basis_matrices_offset.to_le_bytes());

        // Track offsets table
        for (i, &toff) in self.track_offsets.iter().enumerate() {
            let p = 20 + i * 2;
            buffer[p..p + 2].copy_from_slice(&toff.to_le_bytes());
        }

        // Pivot Matrices
        for (i, pivot) in self.pivot_matrices.iter().enumerate() {
            let p = self.pivot_matrices_offset as usize + i * PivotMatrix::SIZE;
            pivot.write_bytes(&mut buffer[p..p + PivotMatrix::SIZE])?;
        }

        // Basis Matrices
        for (i, basis) in self.basis_matrices.iter().enumerate() {
            let p = self.basis_matrices_offset as usize + i * BasisMatrix::SIZE;
            basis.write_bytes(&mut buffer[p..p + BasisMatrix::SIZE])?;
        }

        // Plan curve payloads
        let pool_start = get_4_byte_alignment(
            self.basis_matrices_offset as usize + self.basis_matrices.len() * BasisMatrix::SIZE,
        );
        let (curve_offsets, _) = self.plan_curve_payloads(pool_start);

        // Track Descriptors (and curve offset references)
        for (i, track) in self.tracks.iter().enumerate() {
            let toff = self.track_offsets[i] as usize;
            track.write_descriptor(&mut buffer[toff..], &curve_offsets[i])?;
        }

        // Write Sampled Curve Payloads
        self.write_curve_payloads(buffer, &curve_offsets)?;

        Ok(())
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        let mut buf = vec![0u8; self.size()];
        self.write_bytes(&mut buf)?;
        Ok(buf)
    }

    // Accessors
    pub fn num_frames(&self) -> u16 { self.num_frames }
    pub fn set_num_frames(&mut self, num_frames: u16) { self.num_frames = num_frames; }

    pub fn unknown(&self) -> u32 { self.unknown }
    pub fn set_unknown(&mut self, unknown: u32) { self.unknown = unknown; }

    pub fn tracks(&self) -> &[AnimationTrack] { &self.tracks }
    pub fn tracks_mut(&mut self) -> &mut Vec<AnimationTrack> { &mut self.tracks }

    pub fn pivot_matrices(&self) -> &[PivotMatrix] { &self.pivot_matrices }
    pub fn pivot_matrices_mut(&mut self) -> &mut Vec<PivotMatrix> { &mut self.pivot_matrices }

    pub fn basis_matrices(&self) -> &[BasisMatrix] { &self.basis_matrices }
    pub fn basis_matrices_mut(&mut self) -> &mut Vec<BasisMatrix> { &mut self.basis_matrices }

    pub fn pivot_matrices_offset(&self) -> u32 { self.pivot_matrices_offset }
    pub fn basis_matrices_offset(&self) -> u32 { self.basis_matrices_offset }
    pub fn track_offsets(&self) -> &[u16] { &self.track_offsets }
}
