(function_item
  name: (identifier) @name
  body: (block "{" @header_end) @body) @definition.function

(function_signature_item
  name: (identifier) @name
  ";" @header_end) @definition.function

(struct_item
  name: (type_identifier) @name
  body: (field_declaration_list "{" @header_end) @body) @definition.struct

(struct_item
  name: (type_identifier) @name
  ";" @header_end) @definition.struct

(enum_item
  name: (type_identifier) @name
  body: (enum_variant_list "{" @header_end) @body) @definition.enum

(union_item
  name: (type_identifier) @name
  body: (field_declaration_list "{" @header_end) @body) @definition.union

(trait_item
  name: (type_identifier) @name
  body: (declaration_list "{" @header_end) @body) @definition.trait

(type_item
  name: (type_identifier) @name
  ";" @header_end) @definition.type_alias

(associated_type
  name: (type_identifier) @name
  ";" @header_end) @definition.associated_type

(mod_item
  name: (identifier) @name
  body: (declaration_list "{" @header_end) @body) @definition.module

(mod_item
  name: (identifier) @name
  ";" @header_end) @definition.module

[
  (use_declaration)
  (extern_crate_declaration)
] @import
