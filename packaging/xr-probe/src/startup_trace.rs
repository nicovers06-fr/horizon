//! A rolling current stage and a short list of first-seen startup milestones.
//! No runtime logs, paths or user data.
use std::io::{self, Seek, SeekFrom, Write};

const LINE_WIDTH: usize = 96;

pub(crate) struct StartupTrace<W> {
    output: W,
    current: Option<&'static str>,
    stages: Vec<&'static str>,
}

impl<W: Write + Seek> StartupTrace<W> {
    pub(crate) fn new(output: W) -> Self {
        Self {
            output,
            current: None,
            stages: Vec::new(),
        }
    }

    pub(crate) fn mark(&mut self, stage: &'static str) -> io::Result<()> {
        if self.current == Some(stage) {
            return Ok(());
        }
        let title = format!("Current: {stage}");
        if !title.is_ascii() || title.len() > LINE_WIDTH {
            return Err(io::Error::other("invalid startup stage"));
        }
        let mut line = [b' '; LINE_WIDTH + 1];
        line[..title.len()].copy_from_slice(title.as_bytes());
        line[LINE_WIDTH] = b'\n';
        // Write the current phase before invoking native code. Even when the
        // compositor never returns, the file can be read from Downloads.
        self.output.seek(SeekFrom::Start(0))?;
        self.output.write_all(&line)?;
        self.current = Some(stage);
        if !self.stages.contains(&stage) {
            self.output.seek(SeekFrom::End(0))?;
            writeln!(self.output, "{stage}")?;
            self.stages.push(stage);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_shows_repeated_current_step_while_caller_still_owns_file() {
        let path =
            std::env::temp_dir().join(format!("horizon-startup-test-{}.txt", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        let mut trace = StartupTrace::new(file);
        trace.mark("android_main").unwrap();
        trace.mark("xrWaitFrame").unwrap();
        trace.mark("xrBeginFrame").unwrap();
        trace.mark("xrWaitFrame").unwrap();
        let live = std::fs::read_to_string(&path).unwrap();
        let mut lines = live.lines().map(str::trim_end);
        assert_eq!(lines.next(), Some("Current: xrWaitFrame"));
        assert_eq!(
            lines.collect::<Vec<_>>(),
            ["android_main", "xrWaitFrame", "xrBeginFrame"]
        );
        drop(trace);
        std::fs::remove_file(path).unwrap();
    }
}
