//! Chunk ID constants for ALO and ALA files.

// ALO chunk IDs:
pub const SKELETON: u32 = 0x0000_0200;
pub const BONE_COUNT: u32 = 0x0000_0201;
pub const BONE: u32 = 0x0000_0202;
pub const BONE_NAME: u32 = 0x0000_0203;
pub const BONE_V1: u32 = 0x0000_0205;
pub const BONE_V2: u32 = 0x0000_0206;

pub const MESH: u32 = 0x0000_0400;
pub const MESH_NAME: u32 = 0x0000_0401;
pub const MESH_INFO: u32 = 0x0000_0402;
pub const SUBMESH_MATERIAL: u32 = 0x0001_0100;
pub const SUBMESH_MATERIAL_SHADER_NAME: u32 = 0x0001_0101;
pub const SUBMESH_MATERIAL_INT_PARAM: u32 = 0x0001_0102;
pub const SUBMESH_MATERIAL_FLOAT_PARAM: u32 = 0x0001_0103;
pub const SUBMESH_MATERIAL_FLOAT3_PARAM: u32 = 0x0001_0104;
pub const SUBMESH_MATERIAL_TEX_PARAM: u32 = 0x0001_0105;
pub const SUBMESH_MATERIAL_FLOAT4_PARAM: u32 = 0x0001_0106;
pub const SUBMESH_MATERIAL_PARAM_NAME: u8 = 0x01;
pub const SUBMESH_MATERIAL_PARAM_VALUE: u8 = 0x02;
pub const SUBMESH_DATA: u32 = 0x0001_0000;
pub const SUBMESH_INFO: u32 = 0x0001_0001;
pub const SUBMESH_VERTEX_FORMAT: u32 = 0x0001_0002;
pub const SUBMESH_INDEX_BUF: u32 = 0x0001_0004;
pub const SUBMESH_VERTEX_BUF_V1: u32 = 0x0001_0005;
pub const SUBMESH_VERTEX_BUF_V2: u32 = 0x0001_0007;
pub const SUBMESH_ANIM_MAP: u32 = 0x0001_0006;
pub const SUBMESH_COLLISION: u32 = 0x0000_1200;

pub const LIGHT: u32 = 0x0000_1300;
pub const LIGHT_NAME: u32 = 0x0000_1301;
pub const LIGHT_DATA: u32 = 0x0000_1302;

pub const CONNECTION: u32 = 0x0000_0600;
pub const CONNECTION_COUNT: u32 = 0x0000_0601;
pub const CONNECTION_COUNT_OBJECT: u8 = 0x01;
pub const CONNECTION_COUNT_PROXY: u8 = 0x04;
pub const CONNECTION_COUNT_DAZZLE: u8 = 0x09;
pub const CONNECTION_OBJECT: u32 = 0x0000_0602;
pub const CONNECTION_OBJECT_OBJ: u8 = 0x02;
pub const CONNECTION_OBJECT_BONE: u8 = 0x03;
pub const CONNECTION_PROXY: u32 = 0x0000_0603;
pub const CONNECTION_PROXY_NAME: u8 = 0x05;
pub const CONNECTION_PROXY_BONE: u8 = 0x06;
pub const CONNECTION_PROXY_HIDDEN: u8 = 0x07;
pub const CONNECTION_PROXY_ADSH: u8 = 0x08;
pub const CONNECTION_DAZZLE: u32 = 0x0000_0604;

pub const PARTICLES: u32 = 0x0000_0900;

// ALA Chunk IDs:
#[allow(dead_code)]
pub const ANIMATION_ROOT: u32 = 0x0000_1000;
#[allow(dead_code)]
pub const ANIMATION_HEADER: u32 = 0x0000_1001;
#[allow(dead_code)]
pub const ANIMATION_HEADER_NUM_FRAMES: u8 = 0x01;
#[allow(dead_code)]
pub const ANIMATION_HEADER_FPS: u8 = 0x02;
#[allow(dead_code)]
pub const ANIMATION_HEADER_NUM_BONES: u8 = 0x03;
#[allow(dead_code)]
pub const ANIMATION_HEADER_ROT_FRAME_SIZE: u8 = 0x11;
#[allow(dead_code)]
pub const ANIMATION_HEADER_TRA_FRAME_SIZE: u8 = 0x12;
#[allow(dead_code)]
pub const ANIMATION_HEADER_SCA_FRAME_SIZE: u8 = 0x13;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA: u32 = 0x0000_1002;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER: u32 = 0x0000_1003;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_NAME: u8 = 0x04;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_IDX: u8 = 0x05;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_TRANS_OFFSET: u8 = 0x06;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_TRANS_SCALE: u8 = 0x07;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_SCALE_OFFSET: u8 = 0x08;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_SCALE_SCALE: u8 = 0x09;
#[allow(dead_code)]
pub const ANIMATION_BONE_DATA_HEADER_UNKNOWN: u8 = 0x0a;
