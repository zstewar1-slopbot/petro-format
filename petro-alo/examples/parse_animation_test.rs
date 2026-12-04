use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;
use std::process::exit;

use clap::Parser;
use petro_alo::AlaFile;
use petro_alo::animations::{AnimationTrack, BoneAnimation};

#[derive(Parser)]
struct Args {
    /// The ALA files to parse.
    files: Vec<PathBuf>,
}

fn main() {
    tracing_subscriber::fmt::init();
    let args = Args::parse();

    let mut all_unk = BTreeSet::new();
    for file in &args.files {
        let content = match std::fs::read(file) {
            Ok(content) => content,
            Err(err) => {
                eprintln!("failed to read {}: {err:#}", file.display());
                exit(1);
            }
        };
        let ala = match AlaFile::parse(&content) {
            Ok(ala) => ala,
            Err(err) => {
                eprintln!("failed to parse {}: {err:#}", file.display());
                exit(1);
            }
        };
        println!("{}: {} frames @ {}fps", file.display(), ala.num_frames, ala.fps);
        show_bone_anims(&ala.bone_animations, &mut all_unk, Indent::new(4));
    }
    println!("All discovered values of the unknown property:");
    for unk in all_unk {
        println!("    {unk:?}");
    }
}

fn show_bone_anims(anims: &[BoneAnimation], all_unk: &mut BTreeSet<Option<u32>>, indent: Indent) {
    for bone in anims {
        all_unk.insert(bone.unknown_prop);
        println!(
            "{indent}{} ({}): trans={} rot={} scale={} vis={} step={} unk={:?}",
            bone.name,
            bone.bone_index,
            track_kind(&bone.translations),
            track_kind(&bone.rotations),
            track_kind(&bone.scales),
            bone.visibility.as_ref().map_or(0, Vec::len),
            bone.step.as_ref().map_or(0, Vec::len),
            bone.unknown_prop,
        );
    }
}

fn track_kind<T>(track: &AnimationTrack<T>) -> &'static str {
    match track {
        AnimationTrack::Constant(_) => "const",
        AnimationTrack::Frames(_) => "frames",
    }
}

#[derive(Copy, Clone, Debug)]
struct Indent {
    depth: usize,
}

impl Indent {
    fn new(depth: usize) -> Self {
        Self { depth }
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
