//! Umbrella crate re-exporting Petroglyph file format libraries.
//!
//! Enabled by default via Cargo features:
//! - [`meg`] (`petro-meg`, feature `"meg"`): reader and writer for `.meg` archive files.
//! - [`alo`] (`petro-alo`, feature `"alo"`): parser for `.alo` model/particle files and `.ala`
//!   animation files.
//! - [`chunked`] (`petro-chunked`, feature `"chunked"`): low-level cursor and chunk helpers for
//!   Petroglyph's chunked binary formats.

#[cfg(feature = "alo")]
#[doc(inline)]
pub use petro_alo as alo;

#[cfg(feature = "chunked")]
#[doc(inline)]
pub use petro_chunked as chunked;

#[cfg(feature = "meg")]
#[doc(inline)]
pub use petro_meg as meg;

#[cfg(test)]
mod tests {
    #[cfg(feature = "alo")]
    #[test]
    fn reexports_alo() {
        assert!(crate::alo::AloFile::parse(&[]).is_err());
        let empty_particle = [0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80];
        let alo =
            crate::alo::AloFile::parse(&empty_particle).expect("minimal particle ALO should parse");
        assert!(alo.objects.is_empty());
    }

    #[cfg(feature = "chunked")]
    #[test]
    fn reexports_chunked() {
        let mut cursor = crate::chunked::cursor::Cursor::full_file(&[1, 0, 0, 0]);
        let val: u32 = cursor.take().expect("u32 should decode");
        assert_eq!(val, 1);
    }

    #[cfg(feature = "meg")]
    #[test]
    fn reexports_meg() {
        let path = crate::meg::path::MegPath::from_str("DATA\\MODELS\\TEST.ALO")
            .expect("valid ASCII MEGA path");
        assert_eq!(path.as_str(), "DATA\\MODELS\\TEST.ALO");
    }
}
