#!/bin/sh
# regenerate-ghc-goldens.sh — pin real GHC's output for the parity corpus.
#
# For every oracle-eligible test case in tests/cases/, tests/ghc/ and
# tests/programs/ this script builds a mechanical GHC twin (the unchanged
# .mll source, prefixed with a header that imports the shared shim
# tests/ghc-golden/MllShim.hs), runs it under runghc, and stores its stdout
# as the golden file tests/ghc-golden/{cases,ghc,programs}/<name>.stdout.
#
# tests/programs/ is the differential program corpus (see its README): whole
# programs rather than feature probes, twinnable by construction — none may
# be excluded, and the loop below refuses an exclusion there. Its programs
# may `import LString`; the twin resolves that to tests/ghc-golden/LString.hs,
# a [Char] port of lib/LString.mll with Lua's index rules.
#
# The goldens are committed artifacts: CI and `cargo test` never need GHC.
# Re-run this script (on a machine with GHC in PATH or ~/.ghcup/bin) only to
# re-pin after adding cases or changing the shim. mata-ll's runtime output is
# diffed against these files by the ghc_oracle_* tests in tests/run_mll.rs.
#
# Cases that cannot be twinned are excluded here, each with a recorded
# reason (see `excluded_reason` below). If a case's mata-ll output is ever
# KNOWN to differ from GHC's, it is still goldened; the difference is pinned
# in tests/ghc-golden/divergent/ and listed in tests/ghc-golden/DIVERGENCES.md
# (currently empty — the historical show divergences are resolved). A
# divergence that aborts the GHC twin itself (an assert encoding mata-ll's
# output fails under GHC) cannot be goldened; exclude it with a "diverges:"
# reason and document it in DIVERGENCES.md.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
tests=$here/tests
gold=$tests/ghc-golden

# --- locate runghc -----------------------------------------------------------
RUNGHC=${RUNGHC:-}
if [ -z "$RUNGHC" ]; then
    if command -v runghc >/dev/null 2>&1; then RUNGHC=runghc
    elif [ -x "$HOME/.ghcup/bin/runghc" ]; then RUNGHC=$HOME/.ghcup/bin/runghc
    else
        echo "error: runghc not found (PATH, ~/.ghcup/bin); set RUNGHC=" >&2
        exit 1
    fi
fi
echo "using $($RUNGHC --version)"

# --- exclusion table ---------------------------------------------------------
# Prints the reason a case is excluded from the oracle corpus; empty output
# means the case is eligible. Keep DIVERGENCES.md in sync for diverges: rows.
excluded_reason() {
    case "$1" in
        # -- FFI / Lua-runtime surfaces: not expressible under GHC ------------
        cases/any_type)                  echo "builtin Any (Lua dynamic value carrier)";;
        cases/int_subtype_keys)          echo "FFI declarations (ffi_tonumber_float)";;
        cases/int_sign_of_zero_boundary) echo "HashMap builtins, JSON FFI library";;
        cases/number_host_boundary)      echo "FFI declarations, HashMap builtins, JSON FFI library";;
        cases/any_ffi_marshal)           echo "LuaPure FFI declarations marshalling the builtin Any";;
        cases/bytestring)                echo "ByteString builtins (Lua byte strings)";;
        cases/bytestring_fold_function_accumulator) echo "ByteString builtins (Lua byte strings)";;
        cases/bytestring_fold_nil_result) echo "ByteString builtins (Lua byte strings)";;
        cases/pure_scalar_bare_escape)   echo "ByteString builtins (Lua byte strings)";;
        cases/bytestring_u64_sign_bit)   echo "ByteString + Lua 64-bit wrap-around semantics";;
        cases/caf_forward_reference)     echo "imports LString (Lua string FFI)";;
        cases/constructor_as_rename)     echo "'as \"name\"' constructor-rename syntax (JSON FFI, not Haskell)";;
        cases/constructor_shadowing_json) echo "JSON FFI library";;
        cases/derive_fromjson)           echo "JSON FFI library";;
        cases/derive_generic)            echo "mata-ll Generics substrate (Data.Generics is not GHC's)";;
        cases/generic_deferred_equalities) echo "mata-ll Generics substrate (Data.Generics is not GHC's)";;
        cases/constructor_operators_derives) echo "Generics substrate + JSON FFI library";;
        cases/record_shared_fields_derives) echo "Generics substrate + JSON FFI library";;
        cases/derive_tojson)             echo "JSON FFI library";;
        cases/error_forces_message)      echo "imports LString (Lua string FFI)";;
        cases/exitvalue_prelude)         echo "ExitValue/exit (Lua process control)";;
        cases/ffi)                       echo "FFI declarations";;
        cases/ffi_multi_return)          echo "LuaPure FFI declarations (math.modf multi-return)";;
        cases/ffi_result_forms)          echo "FFI declarations of every call form (LuaPure/LuaIO/LuaTry/LuaCatch/LuaIOCatch/LuaIterator, :method, constant reads): host results have no GHC twin";;
        cases/ffi_nil_convention)        echo "FFI declarations (LuaPure/LuaIO/LuaTry/LuaCatch/LuaIterator over a host chunk built with load): what a value is on the host side has no GHC twin";;
        cases/ffi_boundary_forms)        echo "FFI declarations (every call form, :method and path:method names, callbacks, over a host chunk built with load): what a type is at the Lua boundary has no GHC twin";;
        cases/ffi_constructed_values)    echo "FFI declarations";;
        cases/ffi_maybe_args)            echo "FFI declarations";;
        cases/ffi_action_values)         echo "FFI declarations";;
        cases/ffi_try_catch_values)      echo "FFI declarations";;
        cases/ffi_strictness)            echo "FFI declarations";;
        cases/gadt_syntax_generic_json)  echo "Generics substrate + JSON FFI library";;
        cases/generic_as_rename)         echo "Generics substrate + JSON FFI library (\`as\` renames under Generic)";;
        cases/generic_json)              echo "Generics substrate + JSON FFI library";;
        cases/generic_json_decode)       echo "Generics substrate + JSON FFI library";;
        cases/generic_json_many)         echo "Generics substrate + JSON FFI library";;
        cases/getline)                   echo "reads stdin; LuaUserData FFI";;
        cases/hashmap)                   echo "HashMap builtins (Lua tables)";;
        cases/hashmap_enum_reroot)       echo "HashMap builtins (Lua tables)";;
        cases/hashmap_key_defaulting)    echo "HashMap builtins (Lua tables)";;
        cases/hashmap_nil_values)        echo "HashMap builtins (Lua tables)";;
        cases/hm_lookup_case_fused)      echo "HashMap builtins (Lua tables)";;
        cases/hm_lookup_lazy_operands)   echo "HashMap builtins (Lua tables)";;
        cases/hashmap_structural_keys)   echo "HashMap builtins (Lua tables)";;
        cases/hashmap_dict_form_builtins) echo "HashMap builtins (Lua tables)";;
        cases/hashmap_versions)          echo "HashMap builtins (Lua tables)";;
        cases/exact_let_eager_hm)        echo "HashMap builtins (Lua tables)";;
        cases/integer_json)              echo "Generics substrate + JSON FFI library";;
        cases/json_codec)                echo "JSON FFI library";;
        cases/lbit_64bit_boundary)       echo "LBit (Lua bit-op semantics, deliberately not Data.Bits)";;
        cases/lbit_strict_primitive_arg) echo "LBit (Lua bit-op semantics)";;
        cases/lib_json)                  echo "JSON FFI library";;
        cases/lib_lbit)                  echo "LBit (Lua bit-op semantics)";;
        cases/lib_liolinear)             echo "LIOLinear file FFI + linear types";;
        cases/lib_lmath)                 echo "LMath FFI (Lua math library)";;
        cases/lib_los)                   echo "LOS FFI (clock/env/tmpname: host-dependent)";;
        cases/lib_lstring)               echo "LString FFI (Lua string library)";;
        cases/lib_regex)                 echo "Regex FFI (Lua patterns)";;
        cases/lua_iterator_method)       echo "LuaIterator FFI";;
        cases/luacatch)                  echo "LuaCatch FFI";;
        cases/luadict)                   echo "LuaDict FFI";;
        cases/luadict_enum_ord)          echo "LuaDict deriving (Lua string enum)";;
        cases/poly_recursion_user_class) echo "contains a LuaPure FFI declaration";;
        cases/purehashmap)               echo "LuaPure hash FFI";;
        cases/readline)                  echo "LIO.readLine (Lua io FFI)";;
        cases/string_escapes)            echo "imports LString (Lua string FFI)";;
        cases/export_module)             echo "'export' keyword (Lua module export)";;
        cases/lib_data_map)              echo "mata-ll Data.Map API (values/mapPairs/...) is its own library, not containers";;
        cases/lib_data_map_idiom)        echo "mata-ll Data.Map API is its own library, not containers";;
        cases/lib_data_set)              echo "mata-ll Data.Set/Data.Map API is its own library, not containers";;
        ghc/ghc_regr005)                 echo "HashMap builtins (Lua tables)";;

        # -- linear types: same surface syntax, different core discipline -----
        # Under -XLinearTypes GHC makes constructor fields linear by default
        # and forbids passing a %1-bound scalar to an unrestricted function
        # (e.g. `useOnce (Token n) = n * 2` is GHC-18872); mata-ll counts such
        # a use as the one consumption. The twins are compile-time rejected.
        cases/linear_affine_basic)       echo "GHC's -XLinearTypes rejects unrestricted use of a %1-bound scalar";;
        cases/linear_mult_poly)          echo "GHC's -XLinearTypes rejects unrestricted use of a %1-bound scalar";;
        # -- mata-ll-only grammar / name shadowing ----------------------------
        cases/newtypes)                  echo "'newtype Age = Int' implicit-constructor sugar is not Haskell";;
        cases/constructor_shadowing)     echo "redefines Just/Nothing constructors (Prelude shadowing)";;

        # -- helper modules, not runnable cases -------------------------------
        cases/DiamondLeaf)               echo "helper module (twinned for import, no main)";;
        cases/DiamondMid)                echo "helper module (twinned for import, no main)";;
        cases/DiamondShared)             echo "helper module (twinned for import, no main)";;
        cases/DiamondWest)               echo "helper module (twinned for import, no main)";;
        cases/DiamondEast)               echo "helper module (twinned for import, no main)";;
        cases/EntConA)                   echo "helper module (twinned for import, no main)";;
        cases/EntConB)                   echo "helper module (twinned for import, no main)";;
        cases/EntClassA)                 echo "helper module (twinned for import, no main)";;
        cases/EntClassB)                 echo "helper module (twinned for import, no main)";;
        cases/EntFieldA)                 echo "helper module (twinned for import, no main)";;
        cases/EntFieldB)                 echo "helper module (twinned for import, no main)";;
        cases/EntListA)                  echo "helper module (twinned for import, no main)";;
        cases/EntListB)                  echo "helper module (twinned for import, no main)";;
        cases/EntWireA)                  echo "helper module of entities_runtime_spellings (JSON FFI library, Generics substrate, LuaDict)";;
        cases/EntWireB)                  echo "helper module of entities_runtime_spellings (JSON FFI library, Generics substrate, LuaDict)";;
        cases/entities_runtime_spellings) echo "JSON FFI library, Generics substrate and LuaDict FFI (runtime spellings)";;
        cases/DupConEast)                echo "helper module (twinned for import, no main)";;
        cases/DupConWest)                echo "helper module (twinned for import, no main)";;
        cases/do_pattern_bind_failure)   echo "failure messages with source spans: GHC names the twin's temporary file, the harness compiles with no file name; the partial-pattern message is mata-ll's error string";;
        cases/ExportHelper)              echo "helper module (twinned for import, no main)";;
        cases/FixityOps)                 echo "helper module (twinned for import, no main)";;
        cases/OpQualDefs)                echo "helper module (twinned for import, no main)";;
        cases/MergeNames)                echo "helper module (twinned for import, no main)";;
        cases/OpsExports)                echo "helper module (twinned for import, no main)";;
        cases/AliasCtor)                 echo "helper module (twinned for import, no main)";;
        cases/QualOps)                   echo "helper module (twinned for import, no main)";;
        # Same twin module-resolution gap as qualified_import_instances (Q77
        # seam) — the case mixes a qualified alias with unqualified imports.
        cases/import_merge)              echo "qualified import: twin module resolution gap (Q77 seam)";;
        cases/import_dual_forms)         echo "qualified import: twin module resolution gap (Q77 seam)";;
        # Same twin module-resolution gap as qualified_import_instances (the
        # known Q77 seam: the runghc twin cannot find qualified-imported
        # sibling modules). Lift this exclusion when Q77 fixes the seam.
        cases/qualified_operator_module) echo "qualified import: twin module resolution gap (Q77 seam)";;
        cases/qualified_import_instances) echo "qualified import: twin module resolution gap (Q77 seam)";;
        # A helper the qualified twins import; its own twin cannot be built
        # until the Q77 seam is fixed, so it is recorded here rather than in
        # the helper loop.
        cases/QualShapes)                echo "helper module for qualified twins (Q77 seam)";;
        cases/DualForms)                 echo "helper module (twinned for import, no main)";;
        cases/ReexInner)                 echo "helper module (twinned for import, no main)";;
        cases/ReexJson)                  echo "helper module (twinned for import, no main)";;
        cases/gated_json_derive)         echo "JSON FFI library";;
        cases/ReexUmbrella)              echo "helper module (twinned for import, no main)";;
        cases/ReexGate)                  echo "helper module (twinned for import, no main)";;
        cases/ReexSelf)                  echo "helper module (twinned for import, no main)";;
        cases/ReexOuter)                 echo "helper module (twinned for import, no main)";;
        cases/ReexAlias)                 echo "helper module (twinned for import, no main)";;
        cases/ReexQual)                  echo "helper module (twinned for import, no main)";;
        cases/ItemDefs)                  echo "helper module (twinned for import, no main)";;
        cases/ItemPass)                  echo "helper module (twinned for import, no main)";;
        cases/PrivateHelperLib)          echo "helper module (twinned for import, no main)";;
        cases/ScopeInner)                echo "helper module (twinned for import, no main)";;
        cases/ScopeLeak)                 echo "helper module (twinned for import, no main)";;
        cases/ScopeMid)                  echo "helper module (twinned for import, no main)";;
        cases/ScopeLeft)                 echo "helper module (twinned for import, no main)";;
        cases/ScopeRight)                echo "helper module (twinned for import, no main)";;
        cases/ScopeTake)                 echo "helper module (twinned for import, no main)";;
        cases/ScopeCfgA)                 echo "helper module (twinned for import, no main)";;
        cases/ScopeCfgB)                 echo "helper module (twinned for import, no main)";;
        cases/ScopeStack)                echo "helper module (twinned for import, no main)";;
        cases/ScopeHostLib)              echo "helper module using the 'export' keyword (Lua module export)";;
        cases/DesugarOwn)                echo "helper module (twinned for import, no main)";;
        cases/NamesA)                    echo "helper module (twinned for import, no main)";;
        cases/NamesA_b)                  echo "helper module (twinned for import, no main)";;
        cases/names_lua_globals)         echo "imports LString (Lua string FFI)";;
        cases/names_generic_metadata)    echo "mata-ll Generics substrate (Data.Generics is not GHC's)";;
        cases/FixityInner)               echo "helper module (twinned for import, no main)";;
        cases/FixityOuter)               echo "helper module (twinned for import, no main)";;
        cases/FixityPrivate)             echo "helper module (twinned for import, no main)";;
        cases/FixityListed)              echo "helper module (twinned for import, no main)";;
        cases/FixityHidden)              echo "helper module (twinned for import, no main)";;
        cases/FixityQual)                echo "helper module (twinned for import, no main)";;
        cases/FixityClass)               echo "helper module (twinned for import, no main)";;
        cases/FixityUmbrella)            echo "helper module (twinned for import, no main)";;
        cases/FixityByName)              echo "helper module (twinned for import, no main)";;
        cases/FixityPow)                 echo "helper module (twinned for import, no main)";;
        cases/FixityTypeOps)             echo "helper module (twinned for import, no main)";;
        cases/ConOpDefs)                 echo "helper module (twinned for import, no main)";;
        cases/RecDefs)                   echo "helper module (twinned for import, no main)";;
        cases/EmptyDefs)                 echo "helper module (twinned for import, no main)";;
        cases/SlashOps)                  echo "helper module (twinned for import, no main)";;
        cases/OwnNameDefs)               echo "helper module (twinned for import, no main)";;

        *) : ;;
    esac
}

# --- twin generation ---------------------------------------------------------
gen=$(mktemp -d "${TMPDIR:-/tmp}/mll-ghc-goldens.XXXXXX")
trap 'rm -rf "$gen"' EXIT

pragmas='{-# LANGUAGE GHC2021, GADTs, DataKinds, TypeFamilies, UndecidableInstances, OverloadedRecordDot, LinearTypes #-}'
hiding='import Prelude hiding (length, take, drop, replicate, (!!), (==), (/=), (<), (<=), (>), (>=), elem, (<$>), (<*>))'
# The qualified Prelude import keeps hidden class methods ((==), (<$>), ...)
# visible so test cases can still bind them in instance declarations.
qualprelude='import qualified Prelude as GhcPrelude'

# Rewrite the body of a case for GHC:
#  * Data.List / Data.Foldable also export the names the shim redefines at
#    Int types; hide (bare import) or strip (explicit import list) them
#    so the shim's definitions are unambiguous. Purely mechanical; the
#    imported functions have the same semantics.
rewrite_body() {
    awk '
    /^import Data\.List *$/     { print "import Data.List hiding (length, take, drop, replicate, (!!), elem)"; print "import MllShimDataList"; next }
    /^import Data\.Foldable *$/ { print "import Data.Foldable hiding (length, elem)"; next }
    /^import (Data\.List|Data\.Foldable) *\(/ {
        # strip shim-owned names from an explicit import list
        for (n = split("length take drop replicate (!!) elem", names, " "); n >= 1; n--) {
            gsub(", " names[n] ",", ",");   # middle
            gsub("\\(" names[n] ", ", "("); # first
            gsub(", " names[n] "\\)", ")"); # last
            gsub("\\(" names[n] "\\)$", "()"); # only
        }
        print; next
    }
    { print }
    '
}

# mata-ll now matches GHC's Haskell-2010 `default (Integer, Double)`: an
# unannotated numeric literal defaults to arbitrary-precision `Integer`, with
# `Int` reached only by annotation/unification (see HASKDIFF.md, "Why GHC
# parity"). So the twin injects the SAME default, keeping GHC a faithful referee
# for defaulted arithmetic (overflow included). We inject it after the LAST
# import line — Haskell requires every import to precede any top-level
# declaration, and a case body may carry its own imports (Data.List, …), so it
# cannot go in the header block.
inject_default() {
    awk '
        {
            lines[NR] = $0
            # An import STATEMENT may span lines (a multi-line import
            # list); it continues while its parens are unbalanced, and the
            # default must go after the statement/s last LINE — injecting
            # after the last "^import"-prefixed line split such a list.
            if ($0 ~ /^import /) { in_import = 1; depth = 0 }
            if (in_import) {
                line = $0
                opens = gsub(/\(/, "(", line)
                closes = gsub(/\)/, ")", line)
                depth += opens - closes
                last_import = NR
                if (depth <= 0) in_import = 0
            }
        }
        END {
            for (i = 1; i <= NR; i++) {
                print lines[i]
                if (i == last_import) print "default (Integer, Double)"
            }
        }'
}

# Build the twin for one file. Main-program files get a synthetic
# `module Main where` header; helper-module files (those with their own
# `module X (...) where` line) keep it, and the shim imports are inserted
# directly after it.
#
# A source's own `import Prelude hiding (...)` is folded into the twin's
# header import: GHC takes the UNION of what several imports of one module
# make visible, so left next to the header's `import Prelude hiding (...)`
# it would hide nothing.
make_twin() { # $1 = source .mll, $2 = output .hs
    twin_hiding=$hiding
    twin_src=$1
    own_hidden=$(sed -n 's/^import Prelude hiding *(\(.*\)) *$/\1/p' "$1" | head -1)
    if [ -n "$own_hidden" ]; then
        twin_hiding="${hiding%)}, $own_hidden)"
        twin_src=$gen/.twin-source
        grep -v '^import Prelude hiding' "$1" > "$twin_src"
    fi
    if grep -q '^module ' "$twin_src"; then
        {
            printf '%s\n' "$pragmas"
            awk -v hiding="$twin_hiding" -v qualprelude="$qualprelude" '
                { print }
                /^module .* where *$/ && !done {
                    print hiding; print qualprelude; print "import MllShim"; done = 1
                }
            ' "$twin_src" | rewrite_body | inject_default
        } > "$2"
    else
        {
            printf '%s\nmodule Main where\n%s\n%s\nimport MllShim\n' \
                "$pragmas" "$twin_hiding" "$qualprelude"
            rewrite_body < "$twin_src"
        } | inject_default > "$2"
    fi
}

# Helper modules must be importable by name from the twin directory.
for helper in DiamondLeaf DiamondMid DiamondShared DiamondWest DiamondEast ExportHelper FixityOps OpsExports AliasCtor QualOps ReexInner ReexUmbrella ReexSelf ReexOuter ReexAlias PrivateHelperLib ScopeInner ScopeLeak ScopeMid ScopeLeft ScopeRight ScopeTake ScopeCfgA ScopeCfgB ScopeStack DesugarOwn NamesA NamesA_b FixityInner FixityOuter FixityPrivate FixityListed FixityHidden FixityQual FixityClass FixityUmbrella FixityByName FixityPow FixityTypeOps ConOpDefs RecDefs EmptyDefs SlashOps OwnNameDefs EntConA EntConB EntClassA EntClassB EntFieldA EntFieldB EntListA EntListB ItemDefs ItemPass; do
    make_twin "$tests/cases/$helper.mll" "$gen/$helper.hs"
done

# --- run the corpus ----------------------------------------------------------
rm -rf "$gold/cases" "$gold/ghc" "$gold/programs"
mkdir -p "$gold/cases" "$gold/ghc" "$gold/programs"

# Machine-readable exclusion manifest (committed): "path<TAB>reason" per
# excluded case, regenerated with the goldens. lua-compat.sh consults it
# so a MISSING golden that is not listed here fails loudly instead of
# silently demoting to an exit-0 check, and the oracle-coverage registry
# test (ghc_oracle.rs) asserts every corpus file is either goldened or
# listed. The excluded_reason table above stays the single authority.
manifest=$gold/EXCLUDED.tsv
: > "$manifest"

total=0; pinned=0; skipped=0; failed=0
failures=""

for sub in cases ghc programs; do
    for f in "$tests/$sub"/*.mll; do
        name=$(basename "$f" .mll)
        total=$((total + 1))
        reason=$(excluded_reason "$sub/$name")
        if [ -n "$reason" ] && [ "$sub" = programs ]; then
            echo "error: $sub/$name is excluded ($reason) — the program corpus is twinnable by construction" >&2
            exit 1
        fi
        if [ -n "$reason" ]; then
            skipped=$((skipped + 1))
            printf '%s\t%s\n' "$sub/$name" "$reason" >> "$manifest"
            continue
        fi
        hs=$gen/${sub}_${name}.hs
        make_twin "$f" "$hs"
        out=$gold/$sub/$name.stdout
        # 120s guard against accidental non-termination (perl: no macOS timeout(1))
        if perl -e 'alarm 120; exec @ARGV' -- \
                "$RUNGHC" -i"$gen" -i"$gold" "$hs" > "$out" 2> "$gen/err"; then
            pinned=$((pinned + 1))
        else
            failed=$((failed + 1))
            failures="$failures $sub/$name"
            rm -f "$out"
            echo "FAIL $sub/$name:" >&2
            sed 's/^/    /' "$gen/err" | head -12 >&2
        fi
    done
done

echo "corpus: $total files; goldens pinned: $pinned; excluded: $skipped; failed: $failed"
if [ -n "$failures" ]; then
    echo "unexpected failures (fix the shim, or exclude with a recorded reason):$failures" >&2
    exit 1
fi
