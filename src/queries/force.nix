# SPDX-License-Identifier: MIT
#
# What `tree` reads of the manifest at the attribute path to list it,
# forced. `tree` marks a manifest whose listing throws as stopped, and
# topside evaluates this query for it to read the error.
p: with p; builtins.deepSeq (listingOf target) null
