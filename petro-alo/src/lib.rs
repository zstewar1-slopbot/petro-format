//! Provides support for reading (but not writing) Petroglyph's ALO model/particle files and ALA
//! animation files. Based on Mike Lankamps's excellent documentation of these formats at
//! [modtools.petrolution.net](https://modtools.petrolution.net/).

use std::fmt;

use petro_chunked::chunk::Chunk;
use petro_chunked::cursor::{Cursor, FromCursor};
use petro_chunked::error::message::{FormatDescription, named_chunk, typed_chunk};
use petro_chunked::error::{
    ChunkError, ChunkErrorKind, RequireExt, for_each_unanchored_ctx, with_unanchored_context,
};
use petro_chunked::one_of;

// use crate::animations::BoneAnimation;
use crate::connections::{Connections, ObjectConnection, ProxyConnection};
use crate::context::{
    ValidatingObjectConnection, ValidatingProxyConnection, ValidatingSubmesh, decoding_light,
    decoding_mesh,
};
use crate::object::Object;
use crate::object::light::Light;
use crate::object::mesh::Mesh;
use crate::skeleton::Skeleton;

// pub mod animations;
mod connections;
mod context;
mod ids;
pub mod object;
pub mod skeleton;

/// An ALO model, as documented in the
/// [Alamo Object Model Format](https://modtools.petrolution.net/file-formats/alo-model-format.html).
#[derive(Debug)]
pub struct AloFile {
    /// Skeleton which objects in the mesh attach to.
    pub skeleton: Skeleton,
    /// Objects (meshes and lights) which are attached to the skeleton.
    pub objects: Vec<Object>,
}

impl AloFile {
    /// Parse an AloFile from a slice containing the full file.
    pub fn parse(bytes: &[u8]) -> Result<Self, ChunkError> {
        petro_chunked::decode::<Self>(bytes)
    }
}

impl FormatDescription for AloFile {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an ALO file"
        } else {
            "AloFile"
        })
    }
}

impl<'b> FromCursor<'b> for AloFile {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        let mut skeleton = None;
        let mut objects = Vec::new();
        let mut connections = None;

        while !cursor.is_empty() {
            let chunk: Chunk = cursor.take()?;
            match chunk.id() {
                ids::SKELETON => chunk.collect_chunks(&mut skeleton)?,
                ids::MESH => chunk.with_ctx(decoding_mesh(objects.len()), |chunk| {
                    let mesh = chunk.decode_chunks()?;
                    validate_submesh_bone_mappings(&mesh, skeleton.as_ref())?;
                    objects.push(Object::Mesh(mesh));
                    Ok(())
                })?,
                ids::LIGHT => chunk.with_ctx(decoding_light(objects.len()), |chunk| {
                    let light = chunk.decode_chunks()?;
                    objects.push(Object::Light(light));
                    Ok(())
                })?,
                ids::CONNECTION => chunk.collect_chunks_with_name(
                    typed_chunk::<Connections>(ids::CONNECTION),
                    &mut connections,
                    |cursor| {
                        let connections = cursor.take()?;
                        validate_and_apply_connections(
                            &connections,
                            skeleton.as_mut(),
                            &mut objects,
                        )?;
                        Ok(connections)
                    },
                )?,
                ids::PARTICLES => {
                    // We ignore particle systems for now.
                }
                _ => {
                    return Err(chunk.expected(one_of![
                        typed_chunk::<Skeleton>(ids::SKELETON),
                        typed_chunk::<Mesh>(ids::MESH),
                        typed_chunk::<Light>(ids::LIGHT),
                        typed_chunk::<Connections>(ids::CONNECTION),
                        named_chunk(ids::PARTICLES, "Particles"),
                    ]));
                }
            }
        }
        if !objects.is_empty() {
            connections.require_chunk(ids::CONNECTION, cursor.pos())?;
        }

        Ok(AloFile {
            skeleton: skeleton.unwrap_or_default(),
            objects,
        })
    }
}

/// Validate submesh bone mappings. Requires skeleton to have been defined already.
fn validate_submesh_bone_mappings(
    mesh: &Mesh,
    skeleton: Option<&Skeleton>,
) -> Result<(), ChunkError> {
    for_each_unanchored_ctx(&mesh.submeshes, ValidatingSubmesh, |submesh| {
        if submesh.bone_mappings.is_empty() {
            return Ok(());
        }
        let skeleton = match skeleton {
            Some(ref skeleton) => skeleton,
            None => {
                return Err(ChunkError::new_unanchored(
                    ChunkErrorKind::InvalidChunkStructure,
                    "submesh has bone mappings but skeleton has not been defined yet",
                ));
            }
        };
        for &bone_idx in submesh.bone_mappings.iter() {
            if bone_idx >= skeleton.bones.len() {
                return Err(ChunkError::new_unanchored(
                    ChunkErrorKind::InvalidValue,
                    format!(
                        "mapped bone index {bone_idx} out of range; skeleton has {} bones",
                        skeleton.bones.len()
                    ),
                ));
            }
        }
        Ok(())
    })
}

/// Validate and apply all connections.
fn validate_and_apply_connections(
    connections: &Connections,
    skeleton: Option<&mut Skeleton>,
    objects: &mut [Object],
) -> Result<(), ChunkError> {
    with_unanchored_context("while validating and applying connections", || {
        if connections.objects.is_empty() && connections.proxies.is_empty() {
            return Ok(());
        }
        let skeleton = match skeleton {
            Some(skeleton) => skeleton,
            None => {
                return Err(ChunkError::new_unanchored(
                    ChunkErrorKind::InvalidChunkStructure,
                    "model defines connections, but skeleton has not been defined yet",
                ));
            }
        };
        attach_objects(&connections.objects, skeleton, objects)?;
        attach_proxies(&connections.proxies, skeleton)?;
        Ok(())
    })
}

/// Validates the parent indicies for the object and light connections and applies them to the
/// corresponding mesh/light.
fn attach_objects(
    connections: &[ObjectConnection],
    skeleton: &Skeleton,
    objects: &mut [Object],
) -> Result<(), ChunkError> {
    let mut num_parented_objects = 0;
    let mut parented_objects = vec![false; objects.len()];
    for_each_unanchored_ctx(connections, ValidatingObjectConnection, |obj_conn| {
        if obj_conn.bone >= skeleton.bones.len() {
            return Err(ChunkError::new_unanchored(
                ChunkErrorKind::InvalidValue,
                format!(
                    "connection bone target {} out of range; skeleton has {} bones",
                    obj_conn.bone,
                    skeleton.bones.len()
                ),
            ));
        }
        match objects.get_mut(obj_conn.object) {
            None => {
                return Err(ChunkError::new_unanchored(
                    ChunkErrorKind::InvalidValue,
                    format!(
                        "connection object target {} out of range; file defines {} objects",
                        obj_conn.object,
                        objects.len(),
                    ),
                ));
            }
            Some(obj) => {
                if parented_objects[obj_conn.object] {
                    return Err(ChunkError::new_unanchored(
                        ChunkErrorKind::InvalidValue,
                        format!(
                            "object {} ({}) was connected to a bone more than once",
                            obj_conn.object,
                            obj.kind(),
                        ),
                    ));
                }
                parented_objects[obj_conn.object] = true;
                num_parented_objects += 1;
                obj.set_parent(obj_conn.bone);
            }
        }
        Ok(())
    })?;
    if num_parented_objects < objects.len() {
        return Err(ChunkError::new_unanchored(
            ChunkErrorKind::InvalidValue,
            format!(
                "{} objects were not attached to any bone",
                objects.len() - num_parented_objects,
            ),
        ));
    }
    Ok(())
}

/// Attach proxies to the corresponding bones in the skeleton.
fn attach_proxies(proxies: &[ProxyConnection], skeleton: &mut Skeleton) -> Result<(), ChunkError> {
    for_each_unanchored_ctx(proxies, ValidatingProxyConnection, |proxy_conn| {
        let bone = match skeleton.bones.get_mut(proxy_conn.bone) {
            Some(bone) => bone,
            None => {
                return Err(ChunkError::new_unanchored(
                    ChunkErrorKind::InvalidValue,
                    format!(
                        "proxy connection refers to bone {} but the skeleton only defines {} bones",
                        proxy_conn.bone,
                        skeleton.bones.len(),
                    ),
                ));
            }
        };
        bone.proxies.push(proxy_conn.into());
        Ok(())
    })
}

// /// An ALA animation file.
// #[derive(Debug)]
// pub struct AlaFile {
//     /// Number of animation frames per second.
//     pub fps: f32,
//     /// Animations to apply to various bones.
//     pub bone_animations: Vec<BoneAnimation>,
// }
//
// impl AlaFile {
//     pub fn parse(bytes: &[u8]) -> Result<Self, AloError> {
//         let mut chunks = iter_chunks(bytes);
//         let root = chunks
//             .expect_chunk(ids::ANIMATION_ROOT)
//             .context("Getting the root animation chunk from the ALA file")?;
//
//         chunks
//             .expect_empty()
//             .context("Expected only one top-level chunk")?;
//
//         let mut chunks = root
//             .children()
//             .context("Getting the children of the root chunk")?;
//
//         #[derive(Error, Debug, Copy, Clone)]
//         #[error("Getting the header (chunk 0x00001001")]
//         struct AnimationHeaderCtx;
//
//         let (
//             U32Usize(num_frames),
//             fps,
//             U32Usize(num_bones),
//             rot_frame_size,
//             tra_frame_size,
//             sca_frame_size,
//         ) = chunks
//             .expect_chunk(ids::ANIMATION_HEADER)
//             .context(AnimationHeaderCtx)?
//             .data()
//             .context(AnimationHeaderCtx)?
//             .as_mini_chunks()
//             .expect_sequence((
//                 minichunk::require(ids::ANIMATION_HEADER_NUM_FRAMES),
//                 minichunk::require::<f32>(ids::ANIMATION_HEADER_FPS),
//                 minichunk::require(ids::ANIMATION_HEADER_NUM_BONES),
//                 minichunk::opt(ids::ANIMATION_HEADER_ROT_FRAME_SIZE),
//                 minichunk::opt(ids::ANIMATION_HEADER_TRA_FRAME_SIZE),
//                 minichunk::opt(ids::ANIMATION_HEADER_SCA_FRAME_SIZE),
//             ))
//             .context(AnimationHeaderCtx)?;
//         Ok(match (rot_frame_size, tra_frame_size, sca_frame_size) {
//             (None, None, None) => Self::parse_v1(chunks, num_frames, fps, num_bones)?,
//             (
//                 Some(U32Usize(rot_frame_size)),
//                 Some(U32Usize(tra_frame_size)),
//                 Some(U32Usize(sca_frame_size)),
//             ) => Self::parse_v2(
//                 chunks,
//                 num_frames,
//                 fps,
//                 num_bones,
//                 rot_frame_size,
//                 tra_frame_size,
//                 sca_frame_size,
//             )?,
//             (_, _, _) => Err(FormatError::MixedAnimationFormats)?,
//         })
//     }
// }
//

#[cfg(test)]
mod tests {
    use crate::AloFile;
    use crate::ids;
    use crate::object::Object;
    use crate::object::light::LightType;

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
        assert!(payload.len() <= u8::MAX as usize);
        let mut out = Vec::with_capacity(2 + payload.len());
        out.push(id);
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parse_skeleton_light_and_connections() {
        let mut skel_hdr = Vec::with_capacity(128);
        skel_hdr.extend_from_slice(&1u32.to_le_bytes());
        skel_hdr.resize(128, 0);

        let mut bone_v2 = Vec::with_capacity(60);
        bone_v2.extend_from_slice(&u32::MAX.to_le_bytes());
        bone_v2.extend_from_slice(&1u32.to_le_bytes());
        bone_v2.extend_from_slice(&0u32.to_le_bytes());
        for row in [
            [1.0f32, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ] {
            for v in row {
                bone_v2.extend_from_slice(&v.to_le_bytes());
            }
        }

        let skeleton = container_chunk(
            ids::SKELETON,
            &[
                data_chunk(ids::BONE_COUNT, &skel_hdr),
                container_chunk(
                    ids::BONE,
                    &[
                        data_chunk(ids::BONE_NAME, b"Root\0"),
                        data_chunk(ids::BONE_V2, &bone_v2),
                    ],
                ),
            ],
        );

        let mut light_info = Vec::with_capacity(28);
        light_info.extend_from_slice(&2u32.to_le_bytes());
        for v in [0.25f32, 0.5, 1.0, 2.5, 200.0, 10.0, 0.5, 0.75] {
            light_info.extend_from_slice(&v.to_le_bytes());
        }
        let light = container_chunk(
            ids::LIGHT,
            &[
                data_chunk(ids::LIGHT_NAME, b"Headlight\0"),
                data_chunk(ids::LIGHT_DATA, &light_info),
            ],
        );

        let conn_count = [
            mini_chunk(ids::CONNECTION_COUNT_OBJECT, &1u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_COUNT_PROXY, &1u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_COUNT_DAZZLE, &0u32.to_le_bytes()),
        ]
        .concat();
        let obj_conn = [
            mini_chunk(ids::CONNECTION_OBJECT_OBJ, &0u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_OBJECT_BONE, &0u32.to_le_bytes()),
        ]
        .concat();
        let proxy_conn = [
            mini_chunk(ids::CONNECTION_PROXY_NAME, b"MuzzleFlash_00\0"),
            mini_chunk(ids::CONNECTION_PROXY_BONE, &0u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_PROXY_HIDDEN, &1u32.to_le_bytes()),
        ]
        .concat();
        let connections = container_chunk(
            ids::CONNECTION,
            &[
                data_chunk(ids::CONNECTION_COUNT, &conn_count),
                data_chunk(ids::CONNECTION_OBJECT, &obj_conn),
                data_chunk(ids::CONNECTION_PROXY, &proxy_conn),
            ],
        );

        let file_bytes = [skeleton, light, connections].concat();
        let alo = AloFile::parse(&file_bytes).expect("valid ALO model should parse");

        assert_eq!(alo.skeleton.bones.len(), 1);
        assert_eq!(alo.skeleton.bones[0].name, "Root");
        assert_eq!(alo.skeleton.bones[0].proxies.len(), 1);
        let proxy = &alo.skeleton.bones[0].proxies[0];
        assert_eq!(proxy.name, "MuzzleFlash_00");
        assert!(proxy.hidden);
        assert!(!proxy.alt_decrease_stay_hidden);

        assert_eq!(alo.objects.len(), 1);
        match &alo.objects[0] {
            Object::Light(light) => {
                assert_eq!(light.name, "Headlight");
                assert_eq!(light.light_type, LightType::Spot);
                assert_eq!(light.color, [0.25, 0.5, 1.0]);
                assert_eq!(light.intensity, 2.5);
                assert_eq!(light.far_attenuation_end, 200.0);
                assert_eq!(light.far_attenuation_start, 10.0);
                assert_eq!(light.hotspot_size, 0.5);
                assert_eq!(light.falloff_size, 0.75);
                assert_eq!(light.parent_bone, 0);
            }
            Object::Mesh(_) => panic!("expected light object"),
        }
    }

    #[test]
    fn ignores_top_level_particle_system_chunk() {
        let particle_alo = container_chunk(ids::PARTICLES, &[data_chunk(0, b"fx_sparks\0")]);
        let alo = AloFile::parse(&particle_alo).expect("particle ALO should be accepted");
        assert!(alo.skeleton.bones.is_empty());
        assert!(alo.objects.is_empty());
    }
}
