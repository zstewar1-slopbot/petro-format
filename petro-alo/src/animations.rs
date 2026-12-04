use std::fmt;

use glam::{Quat, Vec3};
use petro_chunked::chunk::Chunk;
use petro_chunked::cursor::{Cursor, FromCursor};
use petro_chunked::error::message::{FormatDescription, NamedChunk, named_chunk};
use petro_chunked::error::{ChunkError, ChunkErrorKind, RequireExt, for_each_unanchored_ctx};
use petro_chunked::minichunk::MiniChunk;
use petro_chunked::wireformat::Usize32;
use petro_chunked::{named_mini_chunk_id, one_of};

use crate::context::{DecodingBoneAnimation, ValidatingBoneAnimation};
use crate::{AlaFile, ids};

/// Keyframe track for a bone property across an animation clip.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimationTrack<T> {
    /// A single value held constant across every frame of the animation.
    Constant(T),
    /// Per-frame values (length equals [`AlaFile::num_frames`]).
    Frames(Vec<T>),
}

impl<T: Copy> AnimationTrack<T> {
    /// Get the value at `frame` (returning the constant value for [`Self::Constant`]).
    pub fn get(&self, frame: usize) -> Option<T> {
        match self {
            Self::Constant(val) => Some(*val),
            Self::Frames(frames) => frames.get(frame).copied(),
        }
    }
}

/// Animation tracks for a single bone in an [`AlaFile`].
#[derive(Debug, Clone)]
pub struct BoneAnimation {
    /// Name of the bone this animation applies to.
    pub name: String,
    /// Index of the bone in the model skeleton that this animation applies to. This should be used
    /// for animation linking rather than [`Self::name`].
    pub bone_index: usize,
    /// Optional unknown property (`0x0a`) from the bone animation header.
    pub unknown_prop: Option<u32>,
    /// Translation track in parent-bone space.
    pub translations: AnimationTrack<Vec3>,
    /// Rotation track in parent-bone space.
    pub rotations: AnimationTrack<Quat>,
    /// Scale track in parent-bone space.
    pub scales: AnimationTrack<Vec3>,
    /// Optional per-frame visibility flags (`true` when visible).
    pub visibility: Option<Vec<bool>>,
    /// Optional per-frame step event flags.
    pub step: Option<Vec<bool>>,
}

/// Root container payload inside chunk `0x00001000`.
pub(crate) struct AlaRoot(pub(crate) AlaFile);

impl FormatDescription for AlaRoot {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an ALA animation root container"
        } else {
            "AlaRoot"
        })
    }
}

impl<'b> FromCursor<'b> for AlaRoot {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        let AnimationHeader { num_frames, fps, num_bones, is_v2 } =
            cursor.take_chunk_data(ids::ANIMATION_HEADER)?;

        let bone_animations = if is_v2 {
            take_v2_bones(cursor, num_frames, num_bones)?
        } else {
            take_v1_bones(cursor, num_frames, num_bones)?
        };

        Ok(Self(AlaFile { num_frames, fps, bone_animations }))
    }
}

/// Header inside chunk `0x00001001`.
struct AnimationHeader {
    num_frames: usize,
    fps: f32,
    num_bones: usize,
    is_v2: bool,
}

impl FormatDescription for AnimationHeader {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an ALA animation header"
        } else {
            "AnimationHeader"
        })
    }
}

impl<'b> FromCursor<'b> for AnimationHeader {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(NumFrames = ids::ANIMATION_HEADER_NUM_FRAMES, "num_frames");
        named_mini_chunk_id!(Fps = ids::ANIMATION_HEADER_FPS, "fps");
        named_mini_chunk_id!(NumBones = ids::ANIMATION_HEADER_NUM_BONES, "num_bones");
        named_mini_chunk_id!(RotFrameSize = ids::ANIMATION_HEADER_ROT_FRAME_SIZE, "rot_frame_size");
        named_mini_chunk_id!(TraFrameSize = ids::ANIMATION_HEADER_TRA_FRAME_SIZE, "tra_frame_size");
        named_mini_chunk_id!(ScaFrameSize = ids::ANIMATION_HEADER_SCA_FRAME_SIZE, "sca_frame_size");

        let mut num_frames: Option<Usize32> = None;
        let mut fps: Option<f32> = None;
        let mut num_bones: Option<Usize32> = None;
        // Note: Some Format #2 exporters leave the frame-size fields uninitialized when the
        // corresponding packed track chunk is 0 bytes, or write 0 when a packed track is present;
        // we record their presence to select Format #2 and derive actual strides from the packed
        // track chunks themselves.
        let mut rot_frame_size: Option<u32> = None;
        let mut tra_frame_size: Option<u32> = None;
        let mut sca_frame_size: Option<u32> = None;

        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                NumFrames::ID => chunk.collect_named(NumFrames, &mut num_frames)?,
                Fps::ID => chunk.collect_named(Fps, &mut fps)?,
                NumBones::ID => chunk.collect_named(NumBones, &mut num_bones)?,
                RotFrameSize::ID => chunk.collect_named(RotFrameSize, &mut rot_frame_size)?,
                TraFrameSize::ID => chunk.collect_named(TraFrameSize, &mut tra_frame_size)?,
                ScaFrameSize::ID => chunk.collect_named(ScaFrameSize, &mut sca_frame_size)?,
                _ => {
                    return Err(chunk.expected(one_of!(
                        NumFrames,
                        Fps,
                        NumBones,
                        RotFrameSize,
                        TraFrameSize,
                        ScaFrameSize
                    )));
                }
            }
        }

        let is_v2 = match (rot_frame_size, tra_frame_size, sca_frame_size) {
            (None, None, None) => false,
            (Some(_), Some(_), Some(_)) => true,
            _ => {
                return Err(ChunkError::new(
                    ChunkErrorKind::InvalidChunkStructure,
                    "animation header mixes Format #1 and Format #2 fields",
                    cursor.pos(),
                ));
            }
        };

        Ok(Self {
            num_frames: num_frames.require(NumFrames, cursor.pos())?.0,
            fps: fps.require(Fps, cursor.pos())?,
            num_bones: num_bones.require(NumBones, cursor.pos())?.0,
            is_v2,
        })
    }
}

/// Parse Format #1 per-bone animation chunks (`0x00001002`).
fn take_v1_bones(
    cursor: &mut Cursor<'_>,
    num_frames: usize,
    num_bones: usize,
) -> Result<Vec<BoneAnimation>, ChunkError> {
    const BONE_DATA: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_DATA, "BoneAnimation");

    let mut bones = Vec::with_capacity(num_bones);
    for idx in 0..num_bones {
        cursor.take_with_ctx(DecodingBoneAnimation(idx), |cursor| {
            let chunk: Chunk = cursor.take()?;
            if chunk.id() != ids::ANIMATION_BONE_DATA {
                return Err(chunk.expected(BONE_DATA));
            }
            let bone = chunk.decode_chunks_with(|cursor| take_v1_bone(cursor, num_frames))?;
            bones.push(bone);
            Ok(())
        })?;
    }
    Ok(bones)
}

fn take_v1_bone(cursor: &mut Cursor<'_>, num_frames: usize) -> Result<BoneAnimation, ChunkError> {
    const TRANS_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_TRANS, "Translations");
    const SCALE_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_SCALE, "Scales");
    const ROT_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_ROT, "Rotations");
    const VIS_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_VISIBILITY, "Visibility");
    const STEP_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_STEP, "Step");

    let BoneHeaderV1 {
        name,
        bone_index,
        trans_offset,
        trans_scale,
        scale_offset,
        scale_scale,
        unknown_prop,
    } = cursor.take_chunk_data(ids::ANIMATION_BONE_DATA_HEADER)?;

    let mut raw_trans: Option<Vec<[u16; 3]>> = None;
    let mut raw_scale: Option<Vec<[u16; 3]>> = None;
    let mut raw_rot: Option<Vec<[i16; 4]>> = None;
    let mut visibility: Option<Vec<bool>> = None;
    let mut step: Option<Vec<bool>> = None;

    while !cursor.is_empty() {
        let chunk: Chunk = cursor.take()?;
        match chunk.id() {
            ids::ANIMATION_BONE_TRANS => {
                chunk.collect_data_with_name(TRANS_CHUNK, &mut raw_trans, |cursor| {
                    take_v1_vec_track(cursor, num_frames, "translation")
                })?;
            }
            ids::ANIMATION_BONE_SCALE => {
                chunk.collect_data_with_name(SCALE_CHUNK, &mut raw_scale, |cursor| {
                    take_v1_vec_track(cursor, num_frames, "scale")
                })?;
            }
            ids::ANIMATION_BONE_ROT => {
                chunk.collect_data_with_name(ROT_CHUNK, &mut raw_rot, |cursor| {
                    take_v1_vec_track(cursor, num_frames, "rotation")
                })?;
            }
            ids::ANIMATION_BONE_VISIBILITY => {
                chunk.collect_data_with_name(VIS_CHUNK, &mut visibility, |cursor| {
                    decode_bit_track(cursor, num_frames)
                })?;
            }
            ids::ANIMATION_BONE_STEP => {
                chunk.collect_data_with_name(STEP_CHUNK, &mut step, |cursor| {
                    decode_bit_track(cursor, num_frames)
                })?;
            }
            _ => {
                return Err(chunk.expected(one_of!(
                    TRANS_CHUNK,
                    SCALE_CHUNK,
                    ROT_CHUNK,
                    VIS_CHUNK,
                    STEP_CHUNK
                )));
            }
        }
    }

    let translations = match raw_trans {
        None => AnimationTrack::Constant(trans_offset),
        Some(items) if items.len() == 1 && num_frames != 1 => {
            AnimationTrack::Constant(dequantize_vec3(items[0], trans_offset, trans_scale))
        }
        Some(items) => AnimationTrack::Frames(
            items.into_iter().map(|raw| dequantize_vec3(raw, trans_offset, trans_scale)).collect(),
        ),
    };

    let scales = match raw_scale {
        None => AnimationTrack::Constant(scale_offset),
        Some(items) if items.len() == 1 && num_frames != 1 => {
            AnimationTrack::Constant(dequantize_vec3(items[0], scale_offset, scale_scale))
        }
        Some(items) => AnimationTrack::Frames(
            items.into_iter().map(|raw| dequantize_vec3(raw, scale_offset, scale_scale)).collect(),
        ),
    };

    let rotations = match raw_rot {
        None => AnimationTrack::Constant(Quat::IDENTITY),
        Some(items) if items.len() == 1 && num_frames != 1 => {
            AnimationTrack::Constant(dequantize_quat(items[0]))
        }
        Some(items) => AnimationTrack::Frames(items.into_iter().map(dequantize_quat).collect()),
    };

    Ok(BoneAnimation {
        name,
        bone_index,
        unknown_prop,
        translations,
        rotations,
        scales,
        visibility,
        step,
    })
}

fn take_v1_vec_track<'b, T: FromCursor<'b>>(
    cursor: &mut Cursor<'b>,
    num_frames: usize,
    kind: &str,
) -> Result<Vec<T>, ChunkError> {
    let pos = cursor.pos();
    let items: Vec<T> = cursor.take()?;
    if items.len() != 1 && items.len() != num_frames {
        return Err(ChunkError::new(
            ChunkErrorKind::InvalidValue,
            format!(
                "expected 1 or {num_frames} {kind} keyframes in Format #1 track, got {}",
                items.len()
            ),
            pos,
        ));
    }
    Ok(items)
}

/// Parse Format #2 bone headers and shared packed keyframe tracks.
fn take_v2_bones(
    cursor: &mut Cursor<'_>,
    num_frames: usize,
    num_bones: usize,
) -> Result<Vec<BoneAnimation>, ChunkError> {
    const BONE_DATA: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_DATA, "BoneAnimation");
    const PACKED_ROT: NamedChunk<&str> = named_chunk(ids::ANIMATION_PACKED_ROT, "PackedRotations");
    const PACKED_TRANS: NamedChunk<&str> =
        named_chunk(ids::ANIMATION_PACKED_TRANS, "PackedTranslations");
    const PACKED_SCALE: NamedChunk<&str> = named_chunk(ids::ANIMATION_PACKED_SCALE, "PackedScales");

    let mut raw_bones = Vec::with_capacity(num_bones);
    let mut packed_rot: Option<Vec<i16>> = None;
    let mut packed_trans: Option<Vec<u16>> = None;
    let mut packed_scale: Option<Vec<u16>> = None;

    while !cursor.is_empty() {
        let chunk: Chunk = cursor.take()?;
        match chunk.id() {
            ids::ANIMATION_BONE_DATA => {
                chunk.with_ctx(DecodingBoneAnimation(raw_bones.len()), |chunk| {
                    let bone =
                        chunk.decode_chunks_with(|cursor| take_v2_bone(cursor, num_frames))?;
                    raw_bones.push(bone);
                    Ok(())
                })?;
            }
            ids::ANIMATION_PACKED_ROT => {
                chunk
                    .collect_data_with_name(PACKED_ROT, &mut packed_rot, |cursor| cursor.take())?;
            }
            ids::ANIMATION_PACKED_TRANS => {
                chunk.collect_data_with_name(PACKED_TRANS, &mut packed_trans, |cursor| {
                    cursor.take()
                })?;
            }
            ids::ANIMATION_PACKED_SCALE => {
                chunk.collect_data_with_name(PACKED_SCALE, &mut packed_scale, |cursor| {
                    cursor.take()
                })?;
            }
            _ => {
                return Err(chunk.expected(one_of!(
                    BONE_DATA,
                    PACKED_ROT,
                    PACKED_TRANS,
                    PACKED_SCALE
                )));
            }
        }
    }

    if raw_bones.len() != num_bones {
        return Err(ChunkError::new(
            ChunkErrorKind::InvalidChunkStructure,
            format!(
                "animation header declared {num_bones} bones, but found {} bone chunks",
                raw_bones.len()
            ),
            cursor.pos(),
        ));
    }

    let packed_rot = packed_rot.unwrap_or_default();
    let packed_trans = packed_trans.unwrap_or_default();
    let packed_scale = packed_scale.unwrap_or_default();

    let rot_stride = compute_packed_stride(packed_rot.len(), num_frames, "rotation", cursor)?;
    let tra_stride = compute_packed_stride(packed_trans.len(), num_frames, "translation", cursor)?;
    let sca_stride = compute_packed_stride(packed_scale.len(), num_frames, "scale", cursor)?;

    let mut bones = Vec::with_capacity(num_bones);
    for_each_unanchored_ctx(&raw_bones, ValidatingBoneAnimation, |raw| {
        let translations = resolve_packed_vec3(
            raw.header.translation_index,
            &packed_trans,
            tra_stride,
            num_frames,
            raw.header.trans_offset,
            raw.header.trans_scale,
            "translation",
        )?;
        let scales = resolve_packed_vec3(
            raw.header.scale_index,
            &packed_scale,
            sca_stride,
            num_frames,
            raw.header.scale_offset,
            raw.header.scale_scale,
            "scale",
        )?;
        let rotations = resolve_packed_quat(
            raw.header.rotation_index,
            &packed_rot,
            rot_stride,
            num_frames,
            raw.header.default_rotation,
        )?;
        bones.push(BoneAnimation {
            name: raw.header.name.clone(),
            bone_index: raw.header.bone_index,
            unknown_prop: raw.header.unknown_prop,
            translations,
            rotations,
            scales,
            visibility: raw.visibility.clone(),
            step: raw.step.clone(),
        });
        Ok(())
    })?;

    Ok(bones)
}

fn compute_packed_stride(
    total_scalars: usize,
    num_frames: usize,
    kind: &str,
    cursor: &Cursor<'_>,
) -> Result<usize, ChunkError> {
    if total_scalars == 0 {
        return Ok(0);
    }
    if num_frames == 0 || !total_scalars.is_multiple_of(num_frames) {
        return Err(ChunkError::new(
            ChunkErrorKind::InvalidValue,
            format!(
                "packed {kind} buffer length ({total_scalars} scalars) is not divisible by \
                num_frames ({num_frames})"
            ),
            cursor.pos(),
        ));
    }
    Ok(total_scalars / num_frames)
}

fn resolve_packed_vec3(
    index: i16,
    packed: &[u16],
    stride: usize,
    num_frames: usize,
    offset: Vec3,
    scale: Vec3,
    kind: &str,
) -> Result<AnimationTrack<Vec3>, ChunkError> {
    if index == -1 {
        return Ok(AnimationTrack::Constant(offset));
    }
    let Ok(idx) = usize::try_from(index) else {
        return Err(ChunkError::new_unanchored(
            ChunkErrorKind::InvalidValue,
            format!("invalid negative {kind} track index {index} (expected -1 or >= 0)"),
        ));
    };
    if idx + 3 > stride {
        return Err(ChunkError::new_unanchored(
            ChunkErrorKind::InvalidValue,
            format!("{kind} track index {idx}..{} exceeds per-frame stride {stride}", idx + 3),
        ));
    }
    let mut frames = Vec::with_capacity(num_frames);
    for frame in 0..num_frames {
        let base = frame * stride + idx;
        let raw = [packed[base], packed[base + 1], packed[base + 2]];
        frames.push(dequantize_vec3(raw, offset, scale));
    }
    Ok(AnimationTrack::Frames(frames))
}

fn resolve_packed_quat(
    index: i16,
    packed: &[i16],
    stride: usize,
    num_frames: usize,
    default_rotation: [i16; 4],
) -> Result<AnimationTrack<Quat>, ChunkError> {
    if index == -1 {
        return Ok(AnimationTrack::Constant(dequantize_quat(default_rotation)));
    }
    let Ok(idx) = usize::try_from(index) else {
        return Err(ChunkError::new_unanchored(
            ChunkErrorKind::InvalidValue,
            format!("invalid negative rotation track index {index} (expected -1 or >= 0)"),
        ));
    };
    if idx + 4 > stride {
        return Err(ChunkError::new_unanchored(
            ChunkErrorKind::InvalidValue,
            format!("rotation track index {idx}..{} exceeds per-frame stride {stride}", idx + 4),
        ));
    }
    let mut frames = Vec::with_capacity(num_frames);
    for frame in 0..num_frames {
        let base = frame * stride + idx;
        let raw = [
            packed[base],
            packed[base + 1],
            packed[base + 2],
            packed[base + 3],
        ];
        frames.push(dequantize_quat(raw));
    }
    Ok(AnimationTrack::Frames(frames))
}

struct BoneV2Raw {
    header: BoneHeaderV2,
    visibility: Option<Vec<bool>>,
    step: Option<Vec<bool>>,
}

fn take_v2_bone(cursor: &mut Cursor<'_>, num_frames: usize) -> Result<BoneV2Raw, ChunkError> {
    const VIS_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_VISIBILITY, "Visibility");
    const STEP_CHUNK: NamedChunk<&str> = named_chunk(ids::ANIMATION_BONE_STEP, "Step");

    let header: BoneHeaderV2 = cursor.take_chunk_data(ids::ANIMATION_BONE_DATA_HEADER)?;
    let mut visibility = None;
    let mut step = None;

    while !cursor.is_empty() {
        let chunk: Chunk = cursor.take()?;
        match chunk.id() {
            ids::ANIMATION_BONE_VISIBILITY => {
                chunk.collect_data_with_name(VIS_CHUNK, &mut visibility, |cursor| {
                    decode_bit_track(cursor, num_frames)
                })?;
            }
            ids::ANIMATION_BONE_STEP => {
                chunk.collect_data_with_name(STEP_CHUNK, &mut step, |cursor| {
                    decode_bit_track(cursor, num_frames)
                })?;
            }
            _ => return Err(chunk.expected(one_of!(VIS_CHUNK, STEP_CHUNK))),
        }
    }

    Ok(BoneV2Raw { header, visibility, step })
}

/// Per-bone header (`0x00001003`) for Format #1.
struct BoneHeaderV1 {
    name: String,
    bone_index: usize,
    trans_offset: Vec3,
    trans_scale: Vec3,
    scale_offset: Vec3,
    scale_scale: Vec3,
    unknown_prop: Option<u32>,
}

impl FormatDescription for BoneHeaderV1 {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "a Format #1 bone animation header"
        } else {
            "BoneAnimationHeaderV1"
        })
    }
}

impl<'b> FromCursor<'b> for BoneHeaderV1 {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(Name = ids::ANIMATION_BONE_DATA_HEADER_NAME, "name");
        named_mini_chunk_id!(BoneIdx = ids::ANIMATION_BONE_DATA_HEADER_IDX, "bone_index");
        named_mini_chunk_id!(
            TransOffset = ids::ANIMATION_BONE_DATA_HEADER_TRANS_OFFSET,
            "trans_offset"
        );
        named_mini_chunk_id!(
            TransScale = ids::ANIMATION_BONE_DATA_HEADER_TRANS_SCALE,
            "trans_scale"
        );
        named_mini_chunk_id!(
            ScaleOffset = ids::ANIMATION_BONE_DATA_HEADER_SCALE_OFFSET,
            "scale_offset"
        );
        named_mini_chunk_id!(
            ScaleScale = ids::ANIMATION_BONE_DATA_HEADER_SCALE_SCALE,
            "scale_scale"
        );
        named_mini_chunk_id!(Unknown = ids::ANIMATION_BONE_DATA_HEADER_UNKNOWN, "unknown_prop");

        let mut name: Option<String> = None;
        let mut bone_index: Option<Usize32> = None;
        let mut trans_offset: Option<Vec3> = None;
        let mut trans_scale: Option<Vec3> = None;
        let mut scale_offset: Option<Vec3> = None;
        let mut scale_scale: Option<Vec3> = None;
        let mut unknown_prop: Option<u32> = None;

        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                Name::ID => chunk.collect_named(Name, &mut name)?,
                BoneIdx::ID => chunk.collect_named(BoneIdx, &mut bone_index)?,
                TransOffset::ID => chunk.collect_named(TransOffset, &mut trans_offset)?,
                TransScale::ID => chunk.collect_named(TransScale, &mut trans_scale)?,
                ScaleOffset::ID => chunk.collect_named(ScaleOffset, &mut scale_offset)?,
                ScaleScale::ID => chunk.collect_named(ScaleScale, &mut scale_scale)?,
                Unknown::ID => chunk.collect_named(Unknown, &mut unknown_prop)?,
                _ => {
                    return Err(chunk.expected(one_of!(
                        Name,
                        BoneIdx,
                        TransOffset,
                        TransScale,
                        ScaleOffset,
                        ScaleScale,
                        Unknown
                    )));
                }
            }
        }

        Ok(Self {
            name: name.require(Name, cursor.pos())?,
            bone_index: bone_index.require(BoneIdx, cursor.pos())?.0,
            trans_offset: trans_offset.require(TransOffset, cursor.pos())?,
            trans_scale: trans_scale.require(TransScale, cursor.pos())?,
            scale_offset: scale_offset.require(ScaleOffset, cursor.pos())?,
            scale_scale: scale_scale.require(ScaleScale, cursor.pos())?,
            unknown_prop,
        })
    }
}

/// Per-bone header (`0x00001003`) for Format #2.
struct BoneHeaderV2 {
    name: String,
    bone_index: usize,
    trans_offset: Vec3,
    trans_scale: Vec3,
    scale_offset: Vec3,
    scale_scale: Vec3,
    unknown_prop: Option<u32>,
    translation_index: i16,
    scale_index: i16,
    rotation_index: i16,
    default_rotation: [i16; 4],
}

impl FormatDescription for BoneHeaderV2 {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "a Format #2 bone animation header"
        } else {
            "BoneAnimationHeaderV2"
        })
    }
}

impl<'b> FromCursor<'b> for BoneHeaderV2 {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(Name = ids::ANIMATION_BONE_DATA_HEADER_NAME, "name");
        named_mini_chunk_id!(BoneIdx = ids::ANIMATION_BONE_DATA_HEADER_IDX, "bone_index");
        named_mini_chunk_id!(
            TransOffset = ids::ANIMATION_BONE_DATA_HEADER_TRANS_OFFSET,
            "trans_offset"
        );
        named_mini_chunk_id!(
            TransScale = ids::ANIMATION_BONE_DATA_HEADER_TRANS_SCALE,
            "trans_scale"
        );
        named_mini_chunk_id!(
            ScaleOffset = ids::ANIMATION_BONE_DATA_HEADER_SCALE_OFFSET,
            "scale_offset"
        );
        named_mini_chunk_id!(
            ScaleScale = ids::ANIMATION_BONE_DATA_HEADER_SCALE_SCALE,
            "scale_scale"
        );
        named_mini_chunk_id!(Unknown = ids::ANIMATION_BONE_DATA_HEADER_UNKNOWN, "unknown_prop");
        named_mini_chunk_id!(TraIdx = ids::ANIMATION_BONE_DATA_HEADER_TRA_IDX, "translation_index");
        named_mini_chunk_id!(ScaIdx = ids::ANIMATION_BONE_DATA_HEADER_SCA_IDX, "scale_index");
        named_mini_chunk_id!(RotIdx = ids::ANIMATION_BONE_DATA_HEADER_ROT_IDX, "rotation_index");
        named_mini_chunk_id!(
            DefaultRot = ids::ANIMATION_BONE_DATA_HEADER_DEFAULT_ROT,
            "default_rotation"
        );

        let mut name: Option<String> = None;
        let mut bone_index: Option<Usize32> = None;
        let mut trans_offset: Option<Vec3> = None;
        let mut trans_scale: Option<Vec3> = None;
        let mut scale_offset: Option<Vec3> = None;
        let mut scale_scale: Option<Vec3> = None;
        let mut unknown_prop: Option<u32> = None;
        let mut translation_index: Option<i16> = None;
        let mut scale_index: Option<i16> = None;
        let mut rotation_index: Option<i16> = None;
        let mut default_rotation: Option<[i16; 4]> = None;

        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                Name::ID => chunk.collect_named(Name, &mut name)?,
                BoneIdx::ID => chunk.collect_named(BoneIdx, &mut bone_index)?,
                TransOffset::ID => chunk.collect_named(TransOffset, &mut trans_offset)?,
                TransScale::ID => chunk.collect_named(TransScale, &mut trans_scale)?,
                ScaleOffset::ID => chunk.collect_named(ScaleOffset, &mut scale_offset)?,
                ScaleScale::ID => chunk.collect_named(ScaleScale, &mut scale_scale)?,
                Unknown::ID => chunk.collect_named(Unknown, &mut unknown_prop)?,
                TraIdx::ID => chunk.collect_named(TraIdx, &mut translation_index)?,
                ScaIdx::ID => chunk.collect_named(ScaIdx, &mut scale_index)?,
                RotIdx::ID => chunk.collect_named(RotIdx, &mut rotation_index)?,
                DefaultRot::ID => chunk.collect_named(DefaultRot, &mut default_rotation)?,
                _ => {
                    return Err(chunk.expected(one_of!(
                        Name,
                        BoneIdx,
                        TransOffset,
                        TransScale,
                        ScaleOffset,
                        ScaleScale,
                        Unknown,
                        TraIdx,
                        ScaIdx,
                        RotIdx,
                        DefaultRot
                    )));
                }
            }
        }

        Ok(Self {
            name: name.require(Name, cursor.pos())?,
            bone_index: bone_index.require(BoneIdx, cursor.pos())?.0,
            trans_offset: trans_offset.require(TransOffset, cursor.pos())?,
            trans_scale: trans_scale.require(TransScale, cursor.pos())?,
            scale_offset: scale_offset.require(ScaleOffset, cursor.pos())?,
            scale_scale: scale_scale.require(ScaleScale, cursor.pos())?,
            unknown_prop,
            translation_index: translation_index.require(TraIdx, cursor.pos())?,
            scale_index: scale_index.require(ScaIdx, cursor.pos())?,
            rotation_index: rotation_index.require(RotIdx, cursor.pos())?,
            default_rotation: default_rotation.require(DefaultRot, cursor.pos())?,
        })
    }
}

/// Unpack a bitmask track (`0x00001007` visibility or `0x00001008` step) of `ceil(num_frames / 8)`
/// bytes into one boolean per frame.
fn decode_bit_track(cursor: &mut Cursor<'_>, num_frames: usize) -> Result<Vec<bool>, ChunkError> {
    let pos = cursor.pos();
    let expected_bytes = num_frames.div_ceil(8);
    let bytes = cursor.take_all();
    if bytes.len() != expected_bytes {
        return Err(ChunkError::new(
            ChunkErrorKind::WrongDataLength,
            format!(
                "expected {expected_bytes} bitmask bytes for {num_frames} frames, got {}",
                bytes.len()
            ),
            pos,
        ));
    }
    let mut flags = Vec::with_capacity(num_frames);
    for frame in 0..num_frames {
        let bit = (bytes[frame / 8] >> (frame % 8)) & 1;
        flags.push(bit != 0);
    }
    Ok(flags)
}

fn dequantize_vec3([x, y, z]: [u16; 3], offset: Vec3, scale: Vec3) -> Vec3 {
    offset + Vec3::new(x as f32, y as f32, z as f32) * scale
}

fn dequantize_quat([x, y, z, w]: [i16; 4]) -> Quat {
    const INV_MAX: f32 = 1.0 / (i16::MAX as f32);
    let q = Quat::from_xyzw(
        x as f32 * INV_MAX,
        y as f32 * INV_MAX,
        z as f32 * INV_MAX,
        w as f32 * INV_MAX,
    );
    if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};

    use crate::animations::AnimationTrack;
    use crate::{AlaFile, ids};

    fn data_chunk(id: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn container_chunk(id: u32, children: &[Vec<u8>]) -> Vec<u8> {
        let total_len: usize = children.iter().map(Vec::len).sum();
        let mut out = Vec::with_capacity(8 + total_len);
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&((total_len as u32) | 0x8000_0000).to_le_bytes());
        for child in children {
            out.extend_from_slice(child);
        }
        out
    }

    fn mini_chunk(id: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + payload.len());
        out.push(id);
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        out
    }

    fn vec3_bytes(v: [f32; 3]) -> [u8; 12] {
        let mut out = [0u8; 12];
        out[0..4].copy_from_slice(&v[0].to_le_bytes());
        out[4..8].copy_from_slice(&v[1].to_le_bytes());
        out[8..12].copy_from_slice(&v[2].to_le_bytes());
        out
    }

    #[test]
    fn parse_v1_animation() {
        let hdr = [
            mini_chunk(ids::ANIMATION_HEADER_NUM_FRAMES, &3u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_FPS, &30.0f32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_NUM_BONES, &1u32.to_le_bytes()),
        ]
        .concat();

        let bone_hdr = [
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_NAME, b"Arm\0"),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_IDX, &2u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_TRANS_OFFSET, &vec3_bytes([1.0, 2.0, 3.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_TRANS_SCALE, &vec3_bytes([0.5, 0.5, 0.5])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_SCALE_OFFSET, &vec3_bytes([1.0, 1.0, 1.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_SCALE_SCALE, &vec3_bytes([0.0, 0.0, 0.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_UNKNOWN, &7u32.to_le_bytes()),
        ]
        .concat();

        // 3 frames of [u16; 3] translations, 1 constant [i16; 4] identity rotation, 3-bit vis=0b101.
        let mut trans_bytes = Vec::new();
        for f in 0u16..3 {
            for c in [f * 2, f * 4, 0] {
                trans_bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let mut rot_bytes = Vec::new();
        for c in [0i16, 0, 0, i16::MAX] {
            rot_bytes.extend_from_slice(&c.to_le_bytes());
        }

        let bone = container_chunk(
            ids::ANIMATION_BONE_DATA,
            &[
                data_chunk(ids::ANIMATION_BONE_DATA_HEADER, &bone_hdr),
                data_chunk(ids::ANIMATION_BONE_TRANS, &trans_bytes),
                data_chunk(ids::ANIMATION_BONE_ROT, &rot_bytes),
                data_chunk(ids::ANIMATION_BONE_VISIBILITY, &[0b0000_0101]),
            ],
        );

        let root =
            container_chunk(ids::ANIMATION_ROOT, &[data_chunk(ids::ANIMATION_HEADER, &hdr), bone]);

        let ala = AlaFile::parse(&root).expect("Format #1 ALA should parse");
        assert_eq!(ala.num_frames, 3);
        assert_eq!(ala.fps, 30.0);
        assert_eq!(ala.bone_animations.len(), 1);
        let b = &ala.bone_animations[0];
        assert_eq!(b.name, "Arm");
        assert_eq!(b.bone_index, 2);
        assert_eq!(b.unknown_prop, Some(7));
        assert_eq!(
            b.translations,
            AnimationTrack::Frames(vec![
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(2.0, 4.0, 3.0),
                Vec3::new(3.0, 6.0, 3.0),
            ])
        );
        assert_eq!(b.scales, AnimationTrack::Constant(Vec3::ONE));
        assert_eq!(b.rotations, AnimationTrack::Constant(Quat::IDENTITY));
        assert_eq!(b.visibility, Some(vec![true, false, true]));
        assert_eq!(b.step, None);
    }

    #[test]
    fn parse_v2_animation() {
        let hdr = [
            mini_chunk(ids::ANIMATION_HEADER_NUM_FRAMES, &2u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_FPS, &15.0f32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_NUM_BONES, &1u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_ROT_FRAME_SIZE, &4u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_TRA_FRAME_SIZE, &3u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_HEADER_SCA_FRAME_SIZE, &0u32.to_le_bytes()),
        ]
        .concat();

        let mut default_rot = [0u8; 8];
        default_rot[6..8].copy_from_slice(&i16::MAX.to_le_bytes());

        let bone_hdr = [
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_NAME, b"Wheel\0"),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_IDX, &1u32.to_le_bytes()),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_TRANS_OFFSET, &vec3_bytes([10.0, 0.0, 0.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_TRANS_SCALE, &vec3_bytes([1.0, 1.0, 1.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_SCALE_OFFSET, &vec3_bytes([1.0, 1.0, 1.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_SCALE_SCALE, &vec3_bytes([1.0, 1.0, 1.0])),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_TRA_IDX, &0i16.to_le_bytes()),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_SCA_IDX, &(-1i16).to_le_bytes()),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_ROT_IDX, &0i16.to_le_bytes()),
            mini_chunk(ids::ANIMATION_BONE_DATA_HEADER_DEFAULT_ROT, &default_rot),
        ]
        .concat();

        let bone = container_chunk(
            ids::ANIMATION_BONE_DATA,
            &[data_chunk(ids::ANIMATION_BONE_DATA_HEADER, &bone_hdr)],
        );

        let mut packed_trans = Vec::new();
        for c in [0u16, 1, 2, 5, 6, 7] {
            packed_trans.extend_from_slice(&c.to_le_bytes());
        }
        let mut packed_rot = Vec::new();
        for c in [0i16, 0, 0, i16::MAX, i16::MAX, 0, 0, 0] {
            packed_rot.extend_from_slice(&c.to_le_bytes());
        }

        // Put 0x100a before 0x1009 to test map-order packed track chunks as seen in game files.
        let root = container_chunk(
            ids::ANIMATION_ROOT,
            &[
                data_chunk(ids::ANIMATION_HEADER, &hdr),
                bone,
                data_chunk(ids::ANIMATION_PACKED_TRANS, &packed_trans),
                data_chunk(ids::ANIMATION_PACKED_ROT, &packed_rot),
            ],
        );

        let ala = AlaFile::parse(&root).expect("Format #2 ALA should parse");
        assert_eq!(ala.num_frames, 2);
        assert_eq!(ala.fps, 15.0);
        let b = &ala.bone_animations[0];
        assert_eq!(b.translations.get(0), Some(Vec3::new(10.0, 1.0, 2.0)));
        assert_eq!(b.translations.get(1), Some(Vec3::new(15.0, 6.0, 7.0)));
        assert_eq!(b.scales, AnimationTrack::Constant(Vec3::ONE));
        assert_eq!(b.rotations.get(0), Some(Quat::IDENTITY));
        assert_eq!(b.rotations.get(1), Some(Quat::from_xyzw(1.0, 0.0, 0.0, 0.0)));
    }
}
