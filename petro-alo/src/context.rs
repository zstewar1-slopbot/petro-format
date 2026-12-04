use std::fmt::{Display, Formatter, Result};

/// A message which says whether an object is a mesh or a light.
#[derive(Debug, Copy, Clone)]
pub(crate) enum ObjectKind {
    Mesh,
    Light,
}

impl Display for ObjectKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.write_str(match *self {
            Self::Mesh => "a mesh",
            Self::Light => "a light",
        })
    }
}

/// Context message for decoding the nth mesh or light in the file.
#[derive(Debug)]
pub(crate) struct DecodingObject {
    /// Index of the object being decoded.
    pub idx: usize,
    /// Which kind of object is being decoded.
    pub kind: ObjectKind,
}

impl Display for DecodingObject {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding object {} ({})", self.idx, self.kind)
    }
}

/// Create context for decoding the nth object as a mesh.
pub(crate) fn decoding_mesh(idx: usize) -> DecodingObject {
    DecodingObject { idx, kind: ObjectKind::Mesh }
}

/// Create context for decoding the nth object as a light.
pub(crate) fn decoding_light(idx: usize) -> DecodingObject {
    DecodingObject { idx, kind: ObjectKind::Light }
}

/// Context message for validating the nth submesh in some parent mesh.
#[derive(Debug)]
pub(crate) struct ValidatingSubmesh(
    /// Index of the submesh being validated.
    pub usize,
);

impl Display for ValidatingSubmesh {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while validating submesh {}", self.0)
    }
}

/// Context message for decoding the object connection at the specified index.
#[derive(Debug)]
pub(crate) struct DecodingObjectConnection(
    /// Index of the object connection being decoded.
    pub usize,
);

impl Display for DecodingObjectConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding object connection {}", self.0)
    }
}

/// Context message for decoding the proxy connection at the specified index.
#[derive(Debug)]
pub(crate) struct DecodingProxyConnection(
    /// Index of the proxy connection being decoded.
    pub usize,
);

impl Display for DecodingProxyConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding proxy connection {}", self.0)
    }
}

/// Context message for decoding the dazzle connection at the specified index.
#[derive(Debug)]
pub(crate) struct DecodingDazzleConnection(
    /// Index of the dazzle connection being decoded.
    pub usize,
);

impl Display for DecodingDazzleConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding dazzle connection {}", self.0)
    }
}

/// Context message for validating the object connection at the specified index.
#[derive(Debug)]
pub(crate) struct ValidatingObjectConnection(
    /// Index of the object connection being validated.
    pub usize,
);

impl Display for ValidatingObjectConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while validating object connection {}", self.0)
    }
}

/// Context message for validating the bone indices on a particular vertex.
#[derive(Debug)]
pub(crate) struct ValidatingVertexBoneIdx(
    /// Index of the vertex being validated.
    pub usize,
);

impl Display for ValidatingVertexBoneIdx {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while validating bone indices for vertex {}", self.0)
    }
}

/// Context message for validating the object connection at the specified index.
#[derive(Debug)]
pub(crate) struct ValidatingProxyConnection(
    /// Index of the proxy connection being validated.
    pub usize,
);

impl Display for ValidatingProxyConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while validating proxy connection {}", self.0)
    }
}

/// Context message saying the bone index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingBone(
    /// Index of the bone being decoded.
    pub usize,
);

impl Display for DecodingBone {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding bone {}", self.0)
    }
}

/// Context message saying the submesh index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingSubmesh(
    /// Index of the submesh being decoded.
    pub usize,
);

impl Display for DecodingSubmesh {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding submesh {}", self.0)
    }
}

/// Context message saying the submesh index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingShaderParam(
    /// Index of the shader param being decoded.
    pub usize,
);

impl Display for DecodingShaderParam {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding shader param {}", self.0)
    }
}

/// Context message saying the primitive index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingPrimitive(
    /// Index of the primitive being decoded.
    pub usize,
);

impl Display for DecodingPrimitive {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding primitive {}", self.0)
    }
}

/// Context message saying the primitive index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingVertex(
    /// Index of the vertex being decoded.
    pub usize,
);

impl Display for DecodingVertex {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding vertex {}", self.0)
    }
}

/// Context message saying the bone animation index being decoded.
#[derive(Debug)]
pub(crate) struct DecodingBoneAnimation(
    /// Index of the bone animation entry being decoded.
    pub usize,
);

impl Display for DecodingBoneAnimation {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while decoding bone animation {}", self.0)
    }
}

/// Context message saying the bone animation index being resolved from packed tracks.
#[derive(Debug)]
pub(crate) struct ValidatingBoneAnimation(
    /// Index of the bone animation entry being validated.
    pub usize,
);

impl Display for ValidatingBoneAnimation {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "while resolving bone animation {}", self.0)
    }
}
