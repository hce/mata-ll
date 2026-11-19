-- Deliberately ill-typed import target for
-- an_error_inside_an_imported_module_is_located_in_that_module
-- (compile_errors.rs): the wrong literal pattern sits in a case
-- alternative of an imported module, so the diagnostic must name this
-- file, this line and the literal's column. Not under tests/cases/ for
-- the reason BrokenIntHelper gives.
module PositionHelper where

classify :: Maybe Int -> Int
classify m =
  case m of
    Nothing -> 0
    Just "a" -> 1
    Just n -> n
