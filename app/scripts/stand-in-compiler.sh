#!/bin/sh
# Stands in for the Windows and macOS C compiler, archiver and resource
# compiler when gate.mjs type-checks Rust code for those systems on Linux.
#
# `cargo check` never links, so the C objects that build scripts ask for only
# have to exist. This script creates them empty. Never use it for a real build.

case " $* " in
  *" -V "*) echo "GNU windres (stand-in)"; exit 0 ;;
  # The cc crate preprocesses a small file to learn which compiler it has.
  *" -E "*) exec cc "$@" ;;
esac

previous=
for argument in "$@"; do
  case "$previous" in -o | --output) : > "$argument" ;; esac
  case "$argument" in
    [-/]out:*) : > "${argument#?out:}" ;;
    [-/]Fo*) : > "${argument#?Fo}" ;;
    *.a | *.lib) : > "$argument" ;;
  esac
  previous=$argument
done
