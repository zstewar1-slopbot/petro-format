use std::fmt;

use petro_chunked::chunk::Chunk;
use petro_chunked::cursor::{Cursor, FromCursor};
use petro_chunked::error::message::{FormatDescription, named_chunk};
use petro_chunked::error::{ChunkError, RequireExt};
use petro_chunked::minichunk::MiniChunk;
use petro_chunked::wireformat::{Bool32, Usize32};
use petro_chunked::{named_mini_chunk_id, one_of};

use crate::context::{DecodingDazzleConnection, DecodingObjectConnection, DecodingProxyConnection};
use crate::ids;
use crate::skeleton::Proxy;

/// Connections found in the ALO file.
#[derive(Debug)]
pub(crate) struct Connections {
    pub(crate) objects: Vec<ObjectConnection>,
    pub(crate) proxies: Vec<ProxyConnection>,
}

impl FormatDescription for Connections {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an ALO connections block"
        } else {
            "Connections"
        })
    }
}

impl<'b> FromCursor<'b> for Connections {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        let ConnectionCount { object_count, proxy_count, dazzle_count } =
            cursor.take_chunk_data(ids::CONNECTION_COUNT)?;

        let mut objects = Vec::with_capacity(object_count);
        for idx in 0..object_count {
            cursor.take_with_ctx(DecodingObjectConnection(idx), |cursor| {
                let object = cursor.take_chunk_data(ids::CONNECTION_OBJECT)?;
                objects.push(object);
                Ok(())
            })?;
        }

        let mut proxies = Vec::with_capacity(proxy_count);
        for idx in 0..proxy_count {
            cursor.take_with_ctx(DecodingProxyConnection(idx), |cursor| {
                let proxy = cursor.take_chunk_data(ids::CONNECTION_PROXY)?;
                proxies.push(proxy);
                Ok(())
            })?;
        }

        for idx in 0..dazzle_count {
            cursor.take_with_ctx(DecodingDazzleConnection(idx), |cursor| {
                let chunk: Chunk = cursor.take()?;
                if chunk.id() != ids::CONNECTION_DAZZLE {
                    return Err(
                        chunk.expected(named_chunk(ids::CONNECTION_DAZZLE, "DazzleConnection"))
                    );
                }
                // We ignore dazzle connections for now.
                Ok(())
            })?;
        }

        Ok(Self { objects, proxies })
    }
}

struct ConnectionCount {
    object_count: usize,
    proxy_count: usize,
    dazzle_count: usize,
}

impl FormatDescription for ConnectionCount {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "the connection counts header"
        } else {
            "ConnectionCount"
        })
    }
}

impl<'b> FromCursor<'b> for ConnectionCount {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(ObjectCount = ids::CONNECTION_COUNT_OBJECT, "object_count");
        named_mini_chunk_id!(ProxyCount = ids::CONNECTION_COUNT_PROXY, "proxy_count");
        named_mini_chunk_id!(DazzleCount = ids::CONNECTION_COUNT_DAZZLE, "dazzle_count");

        let mut object_count: Option<Usize32> = None;
        let mut proxy_count: Option<Usize32> = None;
        let mut dazzle_count: Option<Usize32> = None;
        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                ObjectCount::ID => chunk.collect_named(ObjectCount, &mut object_count)?,
                ProxyCount::ID => chunk.collect_named(ProxyCount, &mut proxy_count)?,
                DazzleCount::ID => chunk.collect_named(DazzleCount, &mut dazzle_count)?,
                _ => return Err(chunk.expected(one_of!(ObjectCount, ProxyCount, DazzleCount))),
            }
        }

        Ok(Self {
            object_count: object_count.require(ObjectCount, cursor.pos())?.0,
            proxy_count: proxy_count.require(ProxyCount, cursor.pos())?.0,
            dazzle_count: dazzle_count.map(|c| c.0).unwrap_or(0),
        })
    }
}

/// An object connection.
#[derive(Debug)]
pub(crate) struct ObjectConnection {
    pub(crate) object: usize,
    pub(crate) bone: usize,
}

impl FormatDescription for ObjectConnection {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "an object-to-bone connection"
        } else {
            "ObjectConnection"
        })
    }
}

impl<'b> FromCursor<'b> for ObjectConnection {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(ObjectIdx = ids::CONNECTION_OBJECT_OBJ, "object");
        named_mini_chunk_id!(BoneIdx = ids::CONNECTION_OBJECT_BONE, "bone");

        let mut object: Option<Usize32> = None;
        let mut bone: Option<Usize32> = None;
        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                ObjectIdx::ID => chunk.collect_named(ObjectIdx, &mut object)?,
                BoneIdx::ID => chunk.collect_named(BoneIdx, &mut bone)?,
                _ => return Err(chunk.expected(one_of!(ObjectIdx, BoneIdx))),
            }
        }

        Ok(Self {
            object: object.require(ObjectIdx, cursor.pos())?.0,
            bone: bone.require(BoneIdx, cursor.pos())?.0,
        })
    }
}

/// A proxy connection.
#[derive(Debug)]
pub(crate) struct ProxyConnection {
    pub(crate) proxy_name: String,
    pub(crate) bone: usize,
    pub(crate) hidden: bool,
    /// When the Alt level of a model is reduced, don't show this proxy. Only show it when the alt
    /// level is reached by increasing alt level.
    pub(crate) alt_decrease_stay_hidden: bool,
}

impl FormatDescription for ProxyConnection {
    fn fmt(f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if f.alternate() {
            "a proxy-to-bone connection"
        } else {
            "ProxyConnection"
        })
    }
}

impl<'b> FromCursor<'b> for ProxyConnection {
    fn take_from(cursor: &mut Cursor<'b>) -> Result<Self, ChunkError> {
        named_mini_chunk_id!(ProxyName = ids::CONNECTION_PROXY_NAME, "proxy_name");
        named_mini_chunk_id!(BoneIdx = ids::CONNECTION_PROXY_BONE, "bone");
        named_mini_chunk_id!(Hidden = ids::CONNECTION_PROXY_HIDDEN, "hidden");
        named_mini_chunk_id!(
            AltDecreaseStayHidden = ids::CONNECTION_PROXY_ADSH,
            "alt_decrease_stay_hidden"
        );

        let mut proxy_name: Option<String> = None;
        let mut bone: Option<Usize32> = None;
        let mut hidden: Option<Bool32> = None;
        let mut alt_decrease_stay_hidden: Option<Bool32> = None;
        while !cursor.is_empty() {
            let chunk: MiniChunk = cursor.take()?;
            match chunk.id() {
                ProxyName::ID => chunk.collect_named(ProxyName, &mut proxy_name)?,
                BoneIdx::ID => chunk.collect_named(BoneIdx, &mut bone)?,
                Hidden::ID => chunk.collect_named(Hidden, &mut hidden)?,
                AltDecreaseStayHidden::ID => {
                    chunk.collect_named(AltDecreaseStayHidden, &mut alt_decrease_stay_hidden)?
                }
                _ => {
                    return Err(chunk.expected(one_of!(
                        ProxyName,
                        BoneIdx,
                        Hidden,
                        AltDecreaseStayHidden
                    )));
                }
            }
        }

        Ok(Self {
            proxy_name: proxy_name.require(ProxyName, cursor.pos())?,
            bone: bone.require(BoneIdx, cursor.pos())?.0,
            hidden: hidden.map(|b| b.0).unwrap_or(false),
            alt_decrease_stay_hidden: alt_decrease_stay_hidden.map(|b| b.0).unwrap_or(false),
        })
    }
}

impl From<&ProxyConnection> for Proxy {
    fn from(conn: &ProxyConnection) -> Self {
        Self {
            name: conn.proxy_name.clone(),
            hidden: conn.hidden,
            alt_decrease_stay_hidden: conn.alt_decrease_stay_hidden,
        }
    }
}
