//! `smysl-core` - kernel types, deterministic codec, surface syntax, diagnostics.
//!
//! This crate is the bottom of the workspace. It is synchronous, performs no I/O beyond
//! what its callers hand it, and links no runtime, HTTP client, or argument parser
//! (rule B). The only wall-clock read in the pure crates is `Hlc::now`, at record
//! creation time (rule D).
//!
//! SM-P1 delivers the kernel types, the deterministic codec, and identity. The surface
//! syntax lands in SM-P2.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

pub mod cbor;
pub mod dec;
pub mod diag;
pub mod edtf;
pub mod error;
pub mod hash;
pub mod ids;
pub mod lang;
pub mod perf;
pub mod quote;
pub mod schema;
pub mod schemas;
pub mod surface;
pub mod types;

pub use cbor::envelope::unit_core_bytes;
pub use cbor::{from_cbor, from_cbor_seq, to_cbor, to_cbor_seq};
pub use dec::{DecError, Decimal};
pub use diag::{Code, Diagnostic, Group, Report, Severity, Span, Subject};
pub use error::{
    CodecError, Error, ExitCode, IdError, IntegrityError, LibError, MergeError, NonDetReason,
    PackError, ParseError, ProviderError, RenderError, ShapeError,
};
pub use hash::{canonical_uid, hash_bytes, verify, Rolling};
pub use ids::{
    is_alias, AgentId, AgentKind, ContentionId, Did, KernelType, Label, LangTag, Mid, Rdid,
    SchemaId, ThreadId, Tid, Uid, UidPrefix, ViewId,
};
pub use types::{
    json_escape, quantise, tokens, Admission, Allen, Attestation, Axis, Calendar, Carry, Commit,
    Commitment, Contention, ContentionStatus, Date, Dating, DatingTarget, DatingValue, Detected,
    DetectionKind, DropReason, Extra, Fidelity, GranularityProfile, Hlc, LabelBinding, Lod,
    Manifest, Op, Optimality, PackInfo, PackMode, ParentKind, PartEntry, PartReading, PartText,
    ProfileEstimator, Record, Redaction, RelKind, Relation, Resolution, ResolutionTarget, Role,
    Rung, SchemaDecl, SourceKind, SourcePolicy, SourceRef, Status, Step, Thread, ThreadSchema,
    TokenEstimator, Unit, UnitCore, UnitCoreBuilder, View, Withdrawal,
};

/// Format versions this implementation accepts in a `@doc` header (§11).
///
/// Two, as of 0.14, and the order is load-bearing: `[0]` is what a document declares when
/// nothing tells the writer otherwise, so **this list grows at the end until the writer is
/// flipped deliberately**. §0.1 of `ROAD_TO_1.0.md` sequences that: readers learn `smysl/1.0`
/// and are *released* first, and only a later cycle makes it what new documents say. Flip the
/// writer before the field has a reader for it and every other implementation refuses the
/// output — §8.2 requires a reader to reject a version absent from its list rather than guess.
pub const FORMAT_VERSIONS_SUPPORTED: &[&str] = &["smysl/0.1", "smysl/1.0"];

/// What a document declares when the writer has nothing better to go on.
///
/// Separate from `FORMAT_VERSIONS_SUPPORTED[0]` because the two stopped meaning the same thing
/// the moment the list grew: the first is *what we emit*, the list is *what we accept*. They
/// were equal in 0.14 and are not now.
///
/// **`smysl/1.0` as of 0.15 — step 3 of §0.1's migration, and it waited a release on purpose.**
/// §8.2 requires a reader to refuse a version absent from its list, so a writer emitting
/// `smysl/1.0` before a release that reads it is in the field produces documents most readers
/// reject. 0.14 taught the readers and wrote nothing new; it is on crates.io; this is safe now
/// and would not have been then.
///
/// The bump carries no format change. Nothing in the specification differs between
/// `smysl/0.1` and `smysl/1.0`, and a document declaring either parses identically — §8.6
/// records what that means: the version marks the format *settled* rather than changed.
pub const FORMAT_VERSION_DEFAULT: &str = "smysl/1.0";

/// The kernel schema this implementation implements (§11).
pub const KERNEL_SCHEMA: &str = "smysl.kernel/0.1";

/// The major component of [`KERNEL_SCHEMA`]. A consumer MUST refuse - never silently
/// degrade - when a store requires a kernel major it does not implement (rule X,
/// `SMY-E002`).
pub const KERNEL_MAJOR: u32 = 0;

/// True if this implementation can read a store declaring `version`.
pub fn format_version_supported(version: &str) -> bool {
    FORMAT_VERSIONS_SUPPORTED.contains(&version)
}

/// The major number of a `smysl.kernel/MAJOR[.MINOR]` schema id, if it is well-formed.
///
/// Only the major is load-bearing: a consumer refuses an unknown kernel major
/// (`SMY-E002`) but degrades gracefully across minors (rule X).
pub fn kernel_major(schema: &str) -> Option<u32> {
    let version = schema.strip_prefix("smysl.kernel/")?;
    let major = version.split('.').next()?;
    major.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_format_and_kernel_versions() {
        assert_eq!(FORMAT_VERSIONS_SUPPORTED, &["smysl/0.1", "smysl/1.0"]);
        // Flipped in 0.15, once 0.14 had put a reader for it on the registry.
        assert_eq!(FORMAT_VERSION_DEFAULT, "smysl/1.0");
        assert!(
            FORMAT_VERSIONS_SUPPORTED.contains(&FORMAT_VERSION_DEFAULT),
            "the version we write must be one we can read"
        );
        assert_eq!(KERNEL_SCHEMA, "smysl.kernel/0.1");
        assert_eq!(kernel_major(KERNEL_SCHEMA), Some(KERNEL_MAJOR));
    }

    /// Accepted is exactly the declared list — no more, and no fewer.
    ///
    /// The "no fewer" half is new. This asserted `smysl/0.1` and then three rejections, one of
    /// which was `smysl/1.0`; when 0.14 added that version the test failed, which was right,
    /// and it would have kept passing had the list grown by something it did not happen to
    /// name. Driving it from the list itself makes it grow with the list.
    #[test]
    fn accepts_only_declared_format_versions() {
        for v in FORMAT_VERSIONS_SUPPORTED {
            assert!(
                format_version_supported(v),
                "`{v}` is declared but not accepted"
            );
        }
        // Close to a supported version is not supported: §8.2 says refuse rather than infer.
        for v in [
            "smysl/0.2",
            "smysl/2.0",
            "smysl/1.1",
            "smysl",
            "",
            "SMYSL/0.1",
        ] {
            assert!(
                !format_version_supported(v),
                "`{v}` is not declared and must not be accepted"
            );
        }
    }

    #[test]
    fn parses_kernel_majors() {
        assert_eq!(kernel_major("smysl.kernel/0"), Some(0));
        assert_eq!(kernel_major("smysl.kernel/0.1"), Some(0));
        assert_eq!(kernel_major("smysl.kernel/12.7"), Some(12));
        assert_eq!(kernel_major("x.sre/1"), None);
        assert_eq!(kernel_major("smysl.kernel/x"), None);
        assert_eq!(kernel_major("smysl.kernel/"), None);
    }

    /// Only the major matters for the refuse-versus-degrade decision of rule X: a minor
    /// bump must stay readable.
    #[test]
    fn kernel_minor_does_not_change_the_major() {
        assert_eq!(
            kernel_major("smysl.kernel/0.9"),
            kernel_major(KERNEL_SCHEMA)
        );
        assert_ne!(
            kernel_major("smysl.kernel/1.0"),
            kernel_major(KERNEL_SCHEMA)
        );
    }
}
