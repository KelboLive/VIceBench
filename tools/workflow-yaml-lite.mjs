// workflow-yaml-lite.mjs — tiny, shared, indentation-based helpers for the
// tools/check-workflow-*.mjs scripts. Not a YAML parser: these only
// understand the narrow shapes GitHub Actions workflow files use for the
// one thing each helper looks for. Kept here instead of duplicated per
// script so a fix to one script's YAML-handling doesn't have to be
// copy-pasted into the others by hand.

// Pull the `paths:` list nested directly under a top-level trigger key
// (`push:` or `pull_request:`), by indentation — returns null if that
// trigger or its `paths:` isn't present at all. "No `paths:` key" means the
// trigger is unfiltered (e.g. repo-meta.yml's push trigger, deliberately
// unfiltered so every push re-checks) — null, NOT an empty list, so callers
// skip it instead of reading a missing filter as one that lists nothing.
//
// Known limitation: only matches a quoted list entry (`- "foo"` / `- 'foo'`),
// which is every `paths:` entry in this repo's workflows today, but not an
// unquoted one (`- foo`) — a workflow switching style would need this
// extended rather than silently reporting an empty list.
export function pathsUnder(lines, triggerKey) {
  let triggerIndent = null;
  let pathsIndent = null;
  let inPaths = false;
  let sawPathsKey = false;
  const paths = [];
  for (const raw of lines) {
    if (!raw.trim()) continue;
    const indent = raw.length - raw.trimStart().length;
    const trimmed = raw.trim();

    if (triggerIndent === null) {
      if (new RegExp(`^${triggerKey}:\\s*$`).test(trimmed)) triggerIndent = indent;
      continue;
    }
    if (indent <= triggerIndent) break; // left the trigger block
    if (!inPaths) {
      if (/^paths:\s*$/.test(trimmed)) {
        inPaths = true;
        pathsIndent = indent;
        sawPathsKey = true;
      }
      continue;
    }
    if (indent <= pathsIndent) break; // left the paths list
    const m = /^-\s*["'](.+)["']\s*$/.exec(trimmed);
    if (m) paths.push(m[1]);
  }
  if (triggerIndent === null || !sawPathsKey) return null;
  return paths;
}
