# SPDX-License-Identifier: MIT
#
# What `configuration tree` uses of the manifest at the attribute path
# to list it, forced, and the refusal the manifest records, raised. Its
# query marks a manifest whose listing throws or that records a refusal
# as stopped, and topside evaluates this query for it to read the error.
p:
with p;
builtins.deepSeq (listingOf target) (
  if (target.refusal or null) != null then throw target.refusal else null
)
