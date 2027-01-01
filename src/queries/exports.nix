# SPDX-License-Identifier: MIT
#
# `export list`: the export record of the manifest at the attribute path, or
# of the top configuration when no path is given, as plain data.
p: with p; {
  manifest = manifestPathOf manifest;
  # A list of entries, each with the `path` it is published under, or
  # null for a manifest that holds no export record.
  exportRecord = if manifest ? exportRecord then exportEntriesOf manifest.exportRecord else null;
  projects = projectsOf manifest;
}
