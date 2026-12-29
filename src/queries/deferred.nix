# SPDX-License-Identifier: MIT
#
# The deferred configuration the walk to the attribute path stops at,
# with what topside needs to know of it, or null when the walk passes
# none. Nothing on the way is finalized, and the entry itself only for
# what `args.deferredRead` asks, so this reads what topside has to find
# before the evaluation that the command reads.
p: with p; deferredOnPath top args.manifestPath
