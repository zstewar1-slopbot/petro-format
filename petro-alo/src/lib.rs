//! Provides support for reading (but not writing) Petroglyph's ALO model/particle files and ALA
//! animation files. Based on Mike Lankamps's excellent documentation of these formats at
//! <https://glyphxtools.github.io>.

use std::fmt;

use petro_chunked::chunk::Chunk;
use petro_chunked::cursor::{Cursor, FromCursor};
use petro_chunked::error::message::{
    FormatDescription, NamedChunk, WhileDecoding, named_chunk, typed_chunk,
};
use petro_chunked::error::{
    ChunkError, ChunkErrorKind, RequireExt, for_each_unanchored_ctx, with_unanchored_context,
};
use petro_chunked::one_of;
use tracing::warn;

use crate::animations::{AlaRoot, BoneAnimation};
use crate::connections::{Connections, ObjectConnection, ProxyConnection};
use crate::context::{
    ValidatingObjectConnection, ValidatingProxyConnection, ValidatingSubmesh, decoding_light,
    decoding_mesh,
};
use crate::object::Object;
use crate::object::light::Light;
use crate::object::mesh::Mesh;
use crate::skeleton::Skeleton;

pub mod animations;
mod connections;
mod context;
mod ids;
pub mod object;
pub mod skeleton;

/// An ALO model or particle system.
#[derive(Debug)]
pub struct AloFile {
    /// Skeleton which objects in the mesh attach to.
    pub skeleton: Skeleton,
    /// Objects (meshes and lights) which are attached to the skeleton.
    pub objects: Vec<Object>,
}

impl AloFile {
    /// Parse an [`AloFile`] from a slice containing the full file, returning an error if unused
    /// trailing bytes remain after the file's root structure.
    pub fn parse(bytes: &[u8]) -> Result<Self, ChunkError> {
        petro_chunked::decode::<Self>(bytes)
    }

    /// Parse an [`AloFile`] from a slice, emitting a [`tracing::warn!`] instead of returning an
    /// error if trailing bytes remain after the end of the file's root structure.
    ///
    /// Some community-edited models leave stale un-truncated bytes after the final `Connections`
    /// (`0x00000600`) chunk that the original engine ignores.
    pub fn parse_allow_trailing(bytes: &[u8]) -> Result<Self, ChunkError> {
        let mut cursor = Cursor::full_file(bytes);
        let res = cursor.take()?;
        if !cursor.is_empty() {
            let offset = cursor.pos();
            let trailing_bytes = cursor.take_all().len();
            warn!(
                offset,
                trailing_bytes,
                "ignoring {trailing_bytes} trailing bytes after ALO file at offset {offset}"
            );
        }
        Ok(res)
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
        const PARTICLES_CHUNK: NamedChunk<&str> = named_chunk(ids::PARTICLES, "Particles");

        let first: Chunk = cursor.take()?;
        let mut skeleton: Skeleton = match first.id() {
            ids::PARTICLES => {
                // We ignore particle systems for now.
                return Ok(AloFile {
                    skeleton: Skeleton::default(),
                    objects: Vec::new(),
                });
            }
            ids::SKELETON => first.decode_chunks()?,
            _ => {
                return Err(first
                    .expected(one_of![typed_chunk::<Skeleton>(ids::SKELETON), PARTICLES_CHUNK,]));
            }
        };

        let mut objects = Vec::new();
        while !cursor.is_empty() {
            let chunk: Chunk = cursor.take()?;
            match chunk.id() {
                ids::MESH => chunk.with_ctx(decoding_mesh(objects.len()), |chunk| {
                    let mesh = chunk.decode_chunks()?;
                    validate_submesh_bone_mappings(&mesh, &skeleton)?;
                    objects.push(Object::Mesh(mesh));
                    Ok(())
                })?,
                ids::LIGHT => chunk.with_ctx(decoding_light(objects.len()), |chunk| {
                    let light = chunk.decode_chunks()?;
                    objects.push(Object::Light(light));
                    Ok(())
                })?,
                ids::CONNECTION => {
                    chunk.decode_chunks_with_ctx(
                        WhileDecoding(typed_chunk::<Connections>(ids::CONNECTION)),
                        |cursor| {
                            let connections = cursor.take()?;
                            validate_and_apply_connections(
                                &connections,
                                &mut skeleton,
                                &mut objects,
                            )
                        },
                    )?;
                    return Ok(AloFile { skeleton, objects });
                }
                _ => {
                    return Err(chunk.expected(one_of![
                        typed_chunk::<Mesh>(ids::MESH),
                        typed_chunk::<Light>(ids::LIGHT),
                        typed_chunk::<Connections>(ids::CONNECTION),
                    ]));
                }
            }
        }

        if !objects.is_empty() {
            None::<()>.require_chunk(ids::CONNECTION, cursor.pos())?;
        }

        Ok(AloFile { skeleton, objects })
    }
}

/// Validate submesh bone mappings against the model's skeleton.
fn validate_submesh_bone_mappings(mesh: &Mesh, skeleton: &Skeleton) -> Result<(), ChunkError> {
    for_each_unanchored_ctx(&mesh.submeshes, ValidatingSubmesh, |submesh| {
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
    skeleton: &mut Skeleton,
    objects: &mut [Object],
) -> Result<(), ChunkError> {
    with_unanchored_context("while validating and applying connections", || {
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

/// An ALA animation file.
#[derive(Debug, Clone)]
pub struct AlaFile {
    /// Number of animation frames in this clip.
    pub num_frames: usize,
    /// Number of animation frames per second.
    pub fps: f32,
    /// Animations to apply to various bones.
    pub bone_animations: Vec<BoneAnimation>,
}

impl AlaFile {
    /// Parse an [`AlaFile`] from a slice containing the full file.
    pub fn parse(bytes: &[u8]) -> Result<Self, ChunkError> {
        petro_chunked::decode::<Self>(bytes)
    }
}

impl FormatDescription for AlaFile {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an ALA animation file"
        } else {
            "AlaFile"
        })
    }
}

impl<'b> FromCursor<'b> for AlaFile {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        let AlaRoot(ala) = cursor.take_chunk_children(ids::ANIMATION_ROOT)?;
        Ok(ala)
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use crate::AloFile;
    use crate::ids;
    use crate::object::Object;
    use crate::object::light::LightType;
    use crate::object::mesh::VertexFormat;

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
        // Skeleton with 1 root bone.
        let mut skel_hdr = Vec::with_capacity(128);
        skel_hdr.extend_from_slice(&1u32.to_le_bytes());
        skel_hdr.resize(128, 0);

        let mut bone_v2 = Vec::with_capacity(60);
        bone_v2.extend_from_slice(&u32::MAX.to_le_bytes()); // parent = None
        bone_v2.extend_from_slice(&1u32.to_le_bytes()); // visible = true
        bone_v2.extend_from_slice(&0u32.to_le_bytes()); // billboard = Disable
        // Identity 3x4 row-major matrix:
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

        // Spot light object.
        let mut light_info = Vec::with_capacity(28);
        light_info.extend_from_slice(&2u32.to_le_bytes()); // Spot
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

        // Connections with object_count=1, proxy_count=1, dazzle_count=0.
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
                assert_eq!(light.color, Vec3::new(0.25, 0.5, 1.0));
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

    #[test]
    fn demotes_skinned_submesh_without_bone_mapping_table() {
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

        let mut mesh_info = Vec::with_capacity(128);
        mesh_info.extend_from_slice(&1u32.to_le_bytes()); // submesh_count = 1
        mesh_info.resize(128, 0);

        let mut submesh_info = Vec::with_capacity(128);
        submesh_info.extend_from_slice(&3u32.to_le_bytes()); // num_verts = 3
        submesh_info.extend_from_slice(&1u32.to_le_bytes()); // num_primitives = 1
        submesh_info.resize(128, 0);

        // 3 v2 vertices (144 bytes each) with placeholder bone_indices=[0; 4], bone_weights=[1,0,0,0]
        let mut vbuf = Vec::with_capacity(3 * 144);
        for _ in 0..3 {
            let start = vbuf.len();
            vbuf.resize(start + 144, 0);
            vbuf[start + 128..start + 132].copy_from_slice(&1.0f32.to_le_bytes());
        }
        let mut ibuf = Vec::with_capacity(6);
        for idx in [0u16, 1, 2] {
            ibuf.extend_from_slice(&idx.to_le_bytes());
        }

        let mesh = container_chunk(
            ids::MESH,
            &[
                data_chunk(ids::MESH_NAME, b"TurretHead\0"),
                data_chunk(ids::MESH_INFO, &mesh_info),
                container_chunk(
                    ids::SUBMESH_MATERIAL,
                    &[data_chunk(
                        ids::SUBMESH_MATERIAL_SHADER_NAME,
                        b"RSkinGloss.fx\0",
                    )],
                ),
                container_chunk(
                    ids::SUBMESH_DATA,
                    &[
                        data_chunk(ids::SUBMESH_INFO, &submesh_info),
                        data_chunk(ids::SUBMESH_VERTEX_FORMAT, b"alD3dVertRSkinNU2\0"),
                        data_chunk(ids::SUBMESH_VERTEX_BUF_V2, &vbuf),
                        data_chunk(ids::SUBMESH_INDEX_BUF, &ibuf),
                    ],
                ),
            ],
        );

        let conn_count = [
            mini_chunk(ids::CONNECTION_COUNT_OBJECT, &1u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_COUNT_PROXY, &0u32.to_le_bytes()),
        ]
        .concat();
        let obj_conn = [
            mini_chunk(ids::CONNECTION_OBJECT_OBJ, &0u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_OBJECT_BONE, &0u32.to_le_bytes()),
        ]
        .concat();
        let connections = container_chunk(
            ids::CONNECTION,
            &[
                data_chunk(ids::CONNECTION_COUNT, &conn_count),
                data_chunk(ids::CONNECTION_OBJECT, &obj_conn),
            ],
        );

        let file_bytes = [skeleton, mesh, connections].concat();
        let alo = AloFile::parse(&file_bytes).expect("unmapped skinned submesh should demote");
        let Object::Mesh(mesh) = &alo.objects[0] else {
            panic!("expected mesh object");
        };
        let submesh = &mesh.submeshes[0];
        assert_eq!(
            submesh.vertex_format,
            VertexFormat::Positions | VertexFormat::Normals | VertexFormat::TexCoords
        );
        assert!(submesh.bone_mappings.is_empty());
        assert!(submesh.vertex_data.bone_indices.is_empty());
        assert!(submesh.vertex_data.bone_weights.is_empty());
    }

    #[test]
    fn rejects_empty_input() {
        let err = AloFile::parse(&[]).expect_err("empty slice should fail to parse");
        assert_eq!(err.kind(), petro_chunked::error::ChunkErrorKind::WrongDataLength);
    }

    #[test]
    fn parse_vs_parse_allow_trailing() {
        let mut skel_hdr = Vec::with_capacity(128);
        skel_hdr.extend_from_slice(&0u32.to_le_bytes());
        skel_hdr.resize(128, 0);
        let skeleton = container_chunk(ids::SKELETON, &[data_chunk(ids::BONE_COUNT, &skel_hdr)]);

        let conn_count = [
            mini_chunk(ids::CONNECTION_COUNT_OBJECT, &0u32.to_le_bytes()),
            mini_chunk(ids::CONNECTION_COUNT_PROXY, &0u32.to_le_bytes()),
        ]
        .concat();
        let connections =
            container_chunk(ids::CONNECTION, &[data_chunk(ids::CONNECTION_COUNT, &conn_count)]);

        let mut with_trailing = [skeleton, connections].concat();
        let valid_end = with_trailing.len();
        with_trailing.extend_from_slice(&[0u8; 32]);

        let err = AloFile::parse(&with_trailing).expect_err("strict parse should reject tail");
        assert_eq!(err.kind(), petro_chunked::error::ChunkErrorKind::WrongDataLength);
        assert_eq!(err.pos(), Some(valid_end));

        let alo = AloFile::parse_allow_trailing(&with_trailing)
            .expect("lenient parse should allow trailing bytes after Connections");
        assert!(alo.skeleton.bones.is_empty());
        assert!(alo.objects.is_empty());
    }
}
