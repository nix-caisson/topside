# SPDX-License-Identifier: MIT
#
# A field of a dependency's pin, as `dependency list` evaluates it,
# forced. Its query marks a field that throws as an error, and topside
# evaluates this query for it to read the error.
p:
with p;
builtins.deepSeq (libOf manifest).dependencies.${args.dependency}.pin.${args.dependencyField} null
