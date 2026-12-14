//! Preparation-only JVM boundary. The game itself does not use this runtime.

use crate::java;
use std::fs::File;
use std::path::Path;

/// A trusted, launcher-owned preparation runtime. This is not a loader for
/// downloaded runtimes, mod code, or arbitrary player commands.
///
/// Each call must finish before returning, report nonzero exit as an error,
/// and use only the given working directory and logs. A runtime that embeds
/// Java must execute in a dedicated preparation process, not in the game or
/// activity process: some vanilla exporters change JVM globals or call exit.
/// The preparer may call the runtime concurrently. A mobile runtime may
/// serialize calls to bound memory without changing the order in each lane.
pub trait ExportRuntime: Sync {
    /// Check the exact major version that this release is pinned to.
    fn verify_version(&self, major: i64) -> Result<(), String>;

    /// Needed only if Horizon's release-matched exporter bundle is missing
    /// or damaged. A runtime with no compiler must return an explicit error.
    fn compile(&self, major: i64, args: &[String], cwd: &Path, log: &File) -> Result<(), String>;

    /// Run one preparation job in an isolated runtime, waiting for exit.
    fn execute(&self, args: &[String], cwd: &Path, log: &File) -> Result<(), String>;
}

pub(crate) enum Engine<'a> {
    Desktop(java::Jdk),
    Provided(&'a dyn ExportRuntime),
}

impl Engine<'_> {
    pub(crate) fn desktop(&self) -> Option<&java::Jdk> {
        match self {
            Self::Desktop(jdk) => Some(jdk),
            Self::Provided(_) => None,
        }
    }

    pub(crate) fn compile(
        &self,
        major: i64,
        args: &[String],
        cwd: &Path,
        log: &File,
    ) -> Result<(), String> {
        match self {
            Self::Desktop(jdk) => java::find(major, &[jdk.home()])?.javac(major, args, log),
            Self::Provided(runtime) => runtime.compile(major, args, cwd, log),
        }
    }

    pub(crate) fn execute(&self, args: &[String], cwd: &Path, log: &File) -> Result<(), String> {
        match self {
            Self::Desktop(jdk) => jdk.java(args, Some(cwd), log),
            Self::Provided(runtime) => runtime.execute(args, cwd, log),
        }
    }

    pub(crate) fn describe_failure(&self, error: String, log: &Path) -> String {
        match self {
            Self::Desktop(jdk) => java::export_failure(error, &jdk.java, log),
            Self::Provided(_) => error,
        }
    }
}
