# SPDX-License-Identifier: MIT
#
# The flake tests/golden.sh puts in place of the `spare` input of the
# fixture flake for the case of an overridden dependency. Its source
# differs from the source the fixture's lock pins, so caisson records
# the dependency as overridden, and it is part of this repository, so
# that record is the same on every run.
{
  outputs = _: { };
}
