## Domain Pack Floors (`assisted-external`)

*   Target engines without built-in MCP automation (such as Unity, Unreal Engine, or Hytale) through staged dropzones and log observation.
*   Keep `kill_on_cleanup: false` so cleanup never closes a user-owned editor window or unsaved project.
*   Capture byte-offset and mtime watermarks on `log_watch_globs` (`Editor.log`, `Saved/Logs/*.log`, `logs/*.log`) before staging so only newly emitted lines are inspected.
*   Wait explicitly for a human observation checkpoint (`AWAITING_HUMAN_OBSERVATION`) before marking visual craft checks complete.
