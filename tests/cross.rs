use mslang::{Value as MslValue, parse, parse_program};
use serde_json::Value;

macro_rules! script {
    ($name:ident, $file:literal) => {
        #[test]
        fn $name() {
            let code = include_str!(concat!("scripts/", $file, ".msl"));
            let expected: Value =
                serde_json::from_str(include_str!(concat!("scripts/", $file, ".expected")))
                    .unwrap();
            let script = parse_program(code).unwrap();
            let actual = script.create_context().exec().unwrap();
            assert_eq!(actual, MslValue::from_json(&expected));
        }
    };
}

macro_rules! ast {
    ($name:ident, $file:literal) => {
        #[test]
        fn $name() {
            let script = parse(include_str!(concat!("ast/", $file, ".msl"))).unwrap();
            let expected: Value =
                serde_json::from_str(include_str!(concat!("ast/", $file, ".json"))).unwrap();
            assert_eq!(script.to_ast(), &expected);
        }
    };
}
script!(script_001_arith, "001-arith");
script!(script_002_string_concat, "002-string-concat");
script!(script_003_for_loop, "003-for-loop");
script!(script_004_while_loop, "004-while-loop");
script!(script_005_modulo, "005-modulo");
script!(script_006_bitand, "006-bitand");
script!(script_007_null_plus, "007-null-plus");
script!(script_008_bool_plus, "008-bool-plus");
script!(script_009_array_coerce, "009-array-coerce");
script!(script_010_array_spread, "010-array-spread");
script!(script_011_string_indexof, "011-string-indexof");
script!(script_012_nested_break, "012-nested-break");
script!(script_013_array_length_set, "013-array-length-set");
script!(script_014_loose_eq_null_bool, "014-loose-eq-null-bool");
script!(script_015_loose_eq_null_zero, "015-loose-eq-null-zero");
script!(
    script_016_loose_eq_null_empty_str,
    "016-loose-eq-null-empty-str"
);
script!(
    script_017_loose_eq_zero_empty_str,
    "017-loose-eq-zero-empty-str"
);
script!(script_018_nan_eq_true, "018-nan-eq-true");
script!(script_019_string_minus_eq_true, "019-string-minus-eq-true");
script!(
    script_020_empty_str_not_eq_null,
    "020-empty-str-not-eq-null"
);
script!(script_021_class_basic, "021-class-basic");
script!(script_022_class_two_instances, "022-class-two-instances");
script!(
    script_023_class_method_calls_method,
    "023-class-method-calls-method"
);
script!(script_024_class_extends_basic, "024-class-extends-basic");
script!(script_025_class_super_ctor, "025-class-super-ctor");
script!(script_026_class_super_method, "026-class-super-method");
script!(script_027_instanceof_basic, "027-instanceof-basic");
script!(script_028_new_error_instanceof, "028-new-error-instanceof");
script!(
    script_029_custom_error_catch_instanceof,
    "029-custom-error-catch-instanceof"
);
script!(script_030_function_ctor_basic, "030-function-ctor-basic");
script!(script_031_function_ctor_method, "031-function-ctor-method");
script!(
    script_032_function_ctor_instanceof,
    "032-function-ctor-instanceof"
);
script!(script_033_pricing_engine, "033-pricing-engine");
script!(script_034_let_block_scope, "034-let-block-scope");
script!(script_035_var_hoisting, "035-var-hoisting");
script!(script_036_const_and_let_mix, "036-const-and-let-mix");
script!(script_037_billing_saas, "037-billing-saas");
script!(script_038_render3d_bmp, "038-render3d-bmp");
script!(script_039_number_to_string, "039-number-to-string");
script!(
    script_040_array_number_to_string,
    "040-array-number-to-string"
);
script!(script_041_json, "041-json");
script!(script_042_object_keys, "042-object-keys");
script!(script_043_string_methods, "043-string-methods");
script!(script_044_number_string, "044-number-string");
script!(script_045_object_maps, "045-object-maps");
script!(script_046_array_higher_order, "046-array-higher-order");
script!(script_047_operator_no_space, "047-operator-no-space");
script!(script_048_array_list_methods, "048-array-list-methods");
script!(script_049_logical_operators, "049-logical-operators");
script!(script_050_strict_conditions, "050-strict-conditions");
script!(
    script_051_looseequal_null_string,
    "051-looseequal-null-string"
);
script!(script_052_instanceof_typename, "052-instanceof-typename");
script!(script_053_object_literal, "053-object-literal");
script!(script_054_data_ops, "054-data-ops");
script!(script_055_number_encoding, "055-number-encoding");
script!(script_056_dates, "056-dates");
script!(script_057_json_instance, "057-json-instance");
script!(script_058_arrow_functions, "058-arrow-functions");
script!(script_059_strict_semantics, "059-strict-semantics");
ast!(ast_01_expression_precedence, "01-expression-precedence");
ast!(ast_02_member_chain, "02-member-chain");
ast!(ast_03_statements, "03-statements");
ast!(ast_04_functions_classes, "04-functions-classes");
ast!(ast_05_columns_after_emoji, "05-columns-after-emoji");
ast!(ast_06_value_call, "06-value-call");
ast!(ast_07_bitwise_precedence, "07-bitwise-precedence");
