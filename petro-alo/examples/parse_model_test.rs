use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::process::exit;

use bitflags::bitflags;
use clap::Parser;
use glam::Vec4Swizzles;
use petro_alo::AloFile;
use petro_alo::object::Object;
use petro_alo::object::light::Light;
use petro_alo::object::mesh::{Mesh, Shader, ShaderParam, Submesh, VertexFormat};
use petro_alo::skeleton::{Bone, Proxy};

bitflags! {
    #[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, PartialOrd, Ord)]
    struct VertexFields: u32 {
        const POS = 0x0000_0001;
        const NORM = 0x0000_0002;
        const TC0 = 0x0000_0004;
        const TC1 = 0x0000_0008;
        const TC2 = 0x0000_0010;
        const TC3 = 0x0000_0020;
        const TC4 = 0x0000_0040;
        const TAN = 0x0000_0080;
        const BIN = 0x0000_0100;
        const COL = 0x0000_0200;
        const BIDX = 0x0000_0400;
        const BWT = 0x0000_0800;
        const BMAP = 0x0000_1000;
    }
}

#[derive(Parser)]
struct Args {
    /// Allow and warn on trailing bytes after the end of the ALO root structure.
    #[arg(long)]
    allow_trailing: bool,
    /// The ALO files to parse.
    files: Vec<PathBuf>,
}

fn main() {
    tracing_subscriber::fmt::init();
    let args = Args::parse();

    let mut formats = BTreeMap::new();
    let mut shaders = BTreeMap::new();
    let mut params = BTreeMap::new();
    for file in &args.files {
        let content = match std::fs::read(file) {
            Ok(content) => content,
            Err(err) => {
                eprintln!("failed to read {}: {err:#}", file.display());
                exit(1);
            }
        };
        let parse_res = if args.allow_trailing {
            AloFile::parse_allow_trailing(&content)
        } else {
            AloFile::parse(&content)
        };
        let alo = match parse_res {
            Ok(alo) => alo,
            Err(err) => {
                eprintln!("failed to parse {}: {err:#}", file.display());
                exit(1);
            }
        };
        println!("{}:", file.display());
        show_model(&alo, &mut formats, &mut shaders, &mut params, Indent::new(4));
    }
    println!("All discovered vertex formats:");
    for (format, fields) in formats {
        println!("{format:?}:");
        for fmt in fields {
            println!("    {fmt:?}");
        }
    }
    println!("All discovered shaders");
    for (name, params) in shaders {
        println!("    {name}: {params:?}");
    }
    println!("All discovered shader params");
    for (name, formats) in params {
        println!("    {name}: {formats:?}");
    }
}

fn show_model(
    model: &AloFile,
    formats: &mut BTreeMap<VertexFormat, BTreeSet<VertexFields>>,
    shaders: &mut BTreeMap<String, BTreeSet<String>>,
    params: &mut BTreeMap<String, BTreeSet<&'static str>>,
    indent: Indent,
) {
    println!("{indent}Skeleton:");
    show_bones(&model.skeleton.bones, None, indent.bump());
    println!("{indent}Objects:");
    show_objects(&model.objects, &model.skeleton.bones, formats, shaders, params, indent.bump());
}

fn show_bones(bones: &[Bone], parent: Option<usize>, indent: Indent) {
    for (idx, bone) in bones.iter().enumerate() {
        if bone.parent == parent {
            println!(
                "{indent}{}: vis={} bb={:?} pos={:?}",
                bone.name,
                bone.visible,
                bone.billboard,
                bone.local_to_global.w_axis.xyz()
            );
            show_proxies(&bone.proxies, indent.bump());
            show_bones(bones, Some(idx), indent.bump());
        }
    }
}

fn show_proxies(proxies: &[Proxy], indent: Indent) {
    for proxy in proxies {
        println!(
            "{indent}Attached: {}, hidden={}, adsh={}",
            proxy.name, proxy.hidden, proxy.alt_decrease_stay_hidden
        );
    }
}

fn show_objects(
    objects: &[Object],
    bones: &[Bone],
    formats: &mut BTreeMap<VertexFormat, BTreeSet<VertexFields>>,
    shaders: &mut BTreeMap<String, BTreeSet<String>>,
    params: &mut BTreeMap<String, BTreeSet<&'static str>>,
    indent: Indent,
) {
    for object in objects {
        match object {
            Object::Mesh(mesh) => show_mesh(mesh, bones, formats, shaders, params, indent),
            Object::Light(light) => show_light(light, bones, indent),
        }
    }
}

fn show_mesh(
    mesh: &Mesh,
    bones: &[Bone],
    formats: &mut BTreeMap<VertexFormat, BTreeSet<VertexFields>>,
    shaders: &mut BTreeMap<String, BTreeSet<String>>,
    params: &mut BTreeMap<String, BTreeSet<&'static str>>,
    indent: Indent,
) {
    print!("{indent}Mesh {}:", mesh.name);
    if mesh.hidden {
        print!(" Hidden");
    }
    if mesh.collision_enabled {
        print!(" Collider");
    }
    println!(" [{}]", bones[mesh.parent_bone].name);
    let indent = indent.bump();
    for (idx, submesh) in mesh.submeshes.iter().enumerate() {
        println!("{indent}Submesh {idx: >2}: vertfmt={:?}", submesh.vertex_format);
        show_shader_params(&submesh.shader, shaders, params, indent.bump());
        formats.entry(submesh.vertex_format).or_default().insert(find_used_vertex_values(submesh));
    }
}

fn show_light(light: &Light, bones: &[Bone], indent: Indent) {
    println!(
        "{indent}Light {}: {:?} color={:?} intensity={} [{}]",
        light.name, light.light_type, light.color, light.intensity, bones[light.parent_bone].name
    );
}

fn show_shader_params(
    shader: &Shader,
    shaders: &mut BTreeMap<String, BTreeSet<String>>,
    params: &mut BTreeMap<String, BTreeSet<&'static str>>,
    indent: Indent,
) {
    println!("{indent}Shader {}", shader.name);
    let shader_param_set = shaders.entry(shader.name.clone()).or_default();
    let indent = indent.bump();
    for (name, value) in &shader.params {
        println!("{indent}{}: {:?}", name, value);
        let ty = match value {
            ShaderParam::Int(_) => "Int",
            ShaderParam::Float(_) => "Float",
            ShaderParam::Float3(_) => "Float3",
            ShaderParam::Texture(_) => "Texture",
            ShaderParam::Float4(_) => "Float4",
        };
        shader_param_set.insert(name.clone());
        params.entry(name.clone()).or_default().insert(ty);
    }
}

fn find_used_vertex_values(submesh: &Submesh) -> VertexFields {
    let mut fields = VertexFields::empty();
    let vertex_data = &submesh.vertex_data;
    if vertex_data.positions.iter().any(|&p| p != [0.0, 0.0, 0.0]) {
        fields |= VertexFields::POS;
    }
    if vertex_data.normals.iter().any(|&n| n != [0.0, 0.0, 0.0]) {
        fields |= VertexFields::NORM;
    }
    if vertex_data.tex_coords[0].iter().any(|&t| t != [0.0, 0.0]) {
        fields |= VertexFields::TC0;
    }
    if vertex_data.tex_coords[1].iter().any(|&t| t != [0.0, 0.0]) {
        fields |= VertexFields::TC1;
    }
    if vertex_data.tex_coords[2].iter().any(|&t| t != [0.0, 0.0]) {
        fields |= VertexFields::TC2;
    }
    if vertex_data.tex_coords[3].iter().any(|&t| t != [0.0, 0.0]) {
        fields |= VertexFields::TC3;
    }
    if vertex_data.tangents.iter().any(|&t| t != [0.0, 0.0, 0.0]) {
        fields |= VertexFields::TAN;
    }
    if vertex_data.binormals.iter().any(|&t| t != [0.0, 0.0, 0.0]) {
        fields |= VertexFields::BIN;
    }
    if vertex_data.colors.iter().any(|&t| t != [0.0, 0.0, 0.0, 0.0]) {
        fields |= VertexFields::COL;
    }
    if vertex_data.bone_indices.iter().any(|&t| t != [0, 0, 0, 0]) {
        fields |= VertexFields::BIDX;
    }
    if vertex_data.bone_weights.iter().any(|&t| t != [0.0, 0.0, 0.0, 0.0]) {
        fields |= VertexFields::BWT;
    }
    if !submesh.bone_mappings.is_empty() {
        fields |= VertexFields::BMAP;
    }
    fields
}

#[derive(Copy, Clone, Debug)]
struct Indent {
    depth: usize,
}

impl Indent {
    fn new(depth: usize) -> Self {
        Self { depth }
    }

    fn bump(&self) -> Indent {
        Indent { depth: self.depth + 4 }
    }
}

impl fmt::Display for Indent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SPACE: &str = "                    ";
        for idx in (0..self.depth).step_by(SPACE.len()) {
            let n = (self.depth - idx).min(SPACE.len());
            f.write_str(&SPACE[..n])?;
        }
        Ok(())
    }
}
