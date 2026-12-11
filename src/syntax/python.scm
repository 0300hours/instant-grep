(function_definition
  name: (identifier) @name
  ":" @header_end
  body: (block) @body) @definition.function

(class_definition
  name: (identifier) @name
  ":" @header_end
  body: (block) @body) @definition.class

(type_alias_statement
  left: (type
    [
      (identifier) @name
      (generic_type (identifier) @name)
    ])) @definition.type_alias

[
  (import_statement)
  (import_from_statement)
  (future_import_statement)
] @import
