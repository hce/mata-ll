-- Helper for the export-list tests: two `module X` entries that pass on
-- two different entities named `helper`.
module ExportConflict (module ScopeLeft, module ScopeRight) where

import ScopeLeft
import ScopeRight
