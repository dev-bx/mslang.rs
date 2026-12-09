//! Числовые таблицы MSLang совпадают с PHP и TypeScript.
#![allow(non_upper_case_globals)]
pub mod variable_type {
    pub const vtUndefined: i32 = 0;
    pub const vtVoid: i32 = 1;
    pub const vtNull: i32 = 2;
    pub const vtInteger: i32 = 3;
    pub const vtFloat: i32 = 3;
    pub const vtNumber: i32 = 3;
    pub const vtString: i32 = 4;
    pub const vtBoolean: i32 = 5;
    pub const vtArray: i32 = 6;
    pub const vtObject: i32 = 7;
    pub const vtFunction: i32 = 8;
    pub const VALUES: &[(&str, i32)] = &[
        ("vtUndefined", vtUndefined),
        ("vtVoid", vtVoid),
        ("vtNull", vtNull),
        ("vtInteger", vtInteger),
        ("vtFloat", vtFloat),
        ("vtNumber", vtNumber),
        ("vtString", vtString),
        ("vtBoolean", vtBoolean),
        ("vtArray", vtArray),
        ("vtObject", vtObject),
        ("vtFunction", vtFunction),
    ];
}
pub mod lexer_type {
    pub const ltNotSet: i32 = 0;
    pub const ltStartCode: i32 = 1;
    pub const ltEndCode: i32 = 2;
    pub const ltCompare: i32 = 3;
    pub const ltColon: i32 = 4;
    pub const ltSemicolon: i32 = 5;
    pub const ltLPar: i32 = 6;
    pub const ltRPar: i32 = 7;
    pub const ltPlus: i32 = 8;
    pub const ltMinus: i32 = 9;
    pub const ltDiv: i32 = 10;
    pub const ltMul: i32 = 11;
    pub const ltMod: i32 = 12;
    pub const ltBitAnd: i32 = 13;
    pub const ltAssign: i32 = 14;
    pub const ltNameSpace: i32 = 15;
    pub const ltNumeric: i32 = 16;
    pub const ltFloat: i32 = 17;
    pub const ltIDStr: i32 = 18;
    pub const ltObjProp: i32 = 19;
    pub const ltIF: i32 = 20;
    pub const ltELSE: i32 = 21;
    pub const ltComma: i32 = 22;
    pub const ltCompareAnd: i32 = 23;
    pub const ltCompareOr: i32 = 24;
    pub const ltString: i32 = 25;
    pub const ltSwitch: i32 = 26;
    pub const ltCase: i32 = 27;
    pub const ltBreak: i32 = 28;
    pub const ltFor: i32 = 29;
    pub const ltWhile: i32 = 30;
    pub const ltEof: i32 = 31;
    pub const ltShortIncrement: i32 = 32;
    pub const ltShortDecrement: i32 = 33;
    pub const ltNegativeIf: i32 = 34;
    pub const ltBracketOpen: i32 = 35;
    pub const ltBracketClose: i32 = 36;
    pub const ltArrayUnpack: i32 = 37;
    pub const ltArraySeparator: i32 = 38;
    pub const ltContinue: i32 = 39;
    pub const ltDefault: i32 = 40;
    pub const ltFunction: i32 = 41;
    pub const ltTry: i32 = 42;
    pub const ltCatch: i32 = 43;
    pub const ltFinally: i32 = 44;
    pub const ltThrow: i32 = 45;
    pub const ltNew: i32 = 46;
    pub const ltClass: i32 = 47;
    pub const ltThis: i32 = 48;
    pub const ltExtends: i32 = 49;
    pub const ltSuper: i32 = 50;
    pub const ltInstanceof: i32 = 51;
    pub const ltLet: i32 = 52;
    pub const ltVar: i32 = 53;
    pub const ltConst: i32 = 54;
    pub const ltBitOr: i32 = 55;
    pub const ltBitXor: i32 = 56;
    pub const ltShiftLeft: i32 = 57;
    pub const ltShiftRight: i32 = 58;
    pub const ltUShiftRight: i32 = 59;
    pub const ltPlusAssign: i32 = 60;
    pub const ltMinusAssign: i32 = 61;
    pub const ltMulAssign: i32 = 62;
    pub const ltDivAssign: i32 = 63;
    pub const ltModAssign: i32 = 64;
    pub const ltQuestion: i32 = 65;
    pub const ltOf: i32 = 66;
    pub const ltTypeof: i32 = 67;
    pub const ltNullish: i32 = 68;
    pub const ltOptionalChain: i32 = 69;
    pub const ltExists: i32 = 70;
    pub const VALUES: &[(&str, i32)] = &[
        ("ltNotSet", ltNotSet),
        ("ltStartCode", ltStartCode),
        ("ltEndCode", ltEndCode),
        ("ltCompare", ltCompare),
        ("ltColon", ltColon),
        ("ltSemicolon", ltSemicolon),
        ("ltLPar", ltLPar),
        ("ltRPar", ltRPar),
        ("ltPlus", ltPlus),
        ("ltMinus", ltMinus),
        ("ltDiv", ltDiv),
        ("ltMul", ltMul),
        ("ltMod", ltMod),
        ("ltBitAnd", ltBitAnd),
        ("ltAssign", ltAssign),
        ("ltNameSpace", ltNameSpace),
        ("ltNumeric", ltNumeric),
        ("ltFloat", ltFloat),
        ("ltIDStr", ltIDStr),
        ("ltObjProp", ltObjProp),
        ("ltIF", ltIF),
        ("ltELSE", ltELSE),
        ("ltComma", ltComma),
        ("ltCompareAnd", ltCompareAnd),
        ("ltCompareOr", ltCompareOr),
        ("ltString", ltString),
        ("ltSwitch", ltSwitch),
        ("ltCase", ltCase),
        ("ltBreak", ltBreak),
        ("ltFor", ltFor),
        ("ltWhile", ltWhile),
        ("ltEof", ltEof),
        ("ltShortIncrement", ltShortIncrement),
        ("ltShortDecrement", ltShortDecrement),
        ("ltNegativeIf", ltNegativeIf),
        ("ltBracketOpen", ltBracketOpen),
        ("ltBracketClose", ltBracketClose),
        ("ltArrayUnpack", ltArrayUnpack),
        ("ltArraySeparator", ltArraySeparator),
        ("ltContinue", ltContinue),
        ("ltDefault", ltDefault),
        ("ltFunction", ltFunction),
        ("ltTry", ltTry),
        ("ltCatch", ltCatch),
        ("ltFinally", ltFinally),
        ("ltThrow", ltThrow),
        ("ltNew", ltNew),
        ("ltClass", ltClass),
        ("ltThis", ltThis),
        ("ltExtends", ltExtends),
        ("ltSuper", ltSuper),
        ("ltInstanceof", ltInstanceof),
        ("ltLet", ltLet),
        ("ltVar", ltVar),
        ("ltConst", ltConst),
        ("ltBitOr", ltBitOr),
        ("ltBitXor", ltBitXor),
        ("ltShiftLeft", ltShiftLeft),
        ("ltShiftRight", ltShiftRight),
        ("ltUShiftRight", ltUShiftRight),
        ("ltPlusAssign", ltPlusAssign),
        ("ltMinusAssign", ltMinusAssign),
        ("ltMulAssign", ltMulAssign),
        ("ltDivAssign", ltDivAssign),
        ("ltModAssign", ltModAssign),
        ("ltQuestion", ltQuestion),
        ("ltOf", ltOf),
        ("ltTypeof", ltTypeof),
        ("ltNullish", ltNullish),
        ("ltOptionalChain", ltOptionalChain),
        ("ltExists", ltExists),
    ];
}
pub mod node_type {
    pub const ntNotSet: i32 = 0;
    pub const ntAssign: i32 = 1;
    pub const ntPlus: i32 = 2;
    pub const ntMinus: i32 = 3;
    pub const ntDiv: i32 = 4;
    pub const ntMul: i32 = 5;
    pub const ntMod: i32 = 6;
    pub const ntBitAnd: i32 = 7;
    pub const ntObjProp: i32 = 8;
    pub const ntNumeric: i32 = 9;
    pub const ntFloat: i32 = 10;
    pub const ntString: i32 = 11;
    pub const ntSubExpression: i32 = 12;
    pub const ntFuncNameSpaceCall: i32 = 13;
    pub const ntFuncCall: i32 = 14;
    pub const ntFuncParam: i32 = 15;
    pub const ntShiftSP: i32 = 16;
    pub const ntIF: i32 = 17;
    pub const ntELSE: i32 = 18;
    pub const ntIFValue: i32 = 19;
    pub const ntIFValueBOOL: i32 = 20;
    pub const ntCompare: i32 = 21;
    pub const ntCompareAnd: i32 = 22;
    pub const ntCompareOr: i32 = 23;
    pub const ntSubCode: i32 = 24;
    pub const ntReturn: i32 = 25;
    pub const ntSuper: i32 = 26;
    pub const ntSwitch: i32 = 27;
    pub const ntCase: i32 = 28;
    pub const ntBreak: i32 = 29;
    pub const ntFor: i32 = 30;
    pub const ntForCompare: i32 = 31;
    pub const ntWhile: i32 = 32;
    pub const ntShortIncrement: i32 = 33;
    pub const ntShortDecrement: i32 = 34;
    pub const ntExpressionCompare: i32 = 35;
    pub const ntExpressionAssign: i32 = 36;
    pub const ntNegativeIf: i32 = 37;
    pub const ntSelfFuncCall: i32 = 38;
    pub const ntContextVariable: i32 = 39;
    pub const ntArray: i32 = 40;
    pub const ntArrayPush: i32 = 41;
    pub const ntBracketGetKey: i32 = 42;
    pub const ntBracketSetKey: i32 = 43;
    pub const ntFuncParamArrayUnpack: i32 = 44;
    pub const ntArrayPushSeparator: i32 = 45;
    pub const ntArrayPushSeparatorKey: i32 = 46;
    pub const ntArrayPushArrayUnpack: i32 = 47;
    pub const ntObjSetPropValue: i32 = 48;
    pub const ntContinue: i32 = 49;
    pub const ntDefault: i32 = 50;
    pub const ntFunctionDef: i32 = 51;
    pub const ntFuncDefParam: i32 = 52;
    pub const ntTry: i32 = 53;
    pub const ntCatch: i32 = 54;
    pub const ntFinally: i32 = 55;
    pub const ntThrow: i32 = 56;
    pub const ntNew: i32 = 57;
    pub const ntClassDecl: i32 = 58;
    pub const ntThis: i32 = 59;
    pub const ntSuperCall: i32 = 60;
    pub const ntSuperMethodCall: i32 = 61;
    pub const ntInstanceof: i32 = 62;
    pub const ntVarDecl: i32 = 63;
    pub const ntBitOr: i32 = 64;
    pub const ntBitXor: i32 = 65;
    pub const ntShiftLeft: i32 = 66;
    pub const ntShiftRight: i32 = 67;
    pub const ntUShiftRight: i32 = 68;
    pub const ntTernary: i32 = 69;
    pub const ntCompoundAssign: i32 = 70;
    pub const ntForOf: i32 = 71;
    pub const ntObject: i32 = 72;
    pub const ntObjectEntry: i32 = 73;
    pub const ntTypeof: i32 = 74;
    pub const ntLogicalAnd: i32 = 75;
    pub const ntLogicalOr: i32 = 76;
    pub const ntCompareNullish: i32 = 77;
    pub const ntNullish: i32 = 78;
    pub const ntOptionalChain: i32 = 79;
    pub const ntExists: i32 = 80;
    pub const ntValueCall: i32 = 81;
}
pub mod compare_type {
    pub const ctEqual: i32 = 1;
    pub const ctNotEqual: i32 = 2;
    pub const ctLess: i32 = 4;
    pub const ctGreat: i32 = 8;
}
pub mod context_type {
    pub const ctNormal: i32 = 0;
    pub const ctAllowBreak: i32 = 1;
    pub const ctReturn: i32 = 2;
    pub const ctFunctionCall: i32 = 3;
    pub const ctCatch: i32 = 4;
}
pub mod interpreter_node_type {
    pub const ntAssignFinish: i32 = 1000;
    pub const ntFuncCallFinish: i32 = 1001;
    pub const ntSubExpressionFinish: i32 = 1002;
    pub const ntFuncParamFinish: i32 = 1003;
    pub const ntIFFinish: i32 = 1004;
    pub const ntIFValueFinish: i32 = 1005;
    pub const ntIFValueBOOLFinish: i32 = 1006;
    pub const ntSubCodeFinish: i32 = 1007;
    pub const ntForLoop: i32 = 1008;
    pub const ntForCompareFinish: i32 = 1009;
    pub const ntReturnFinish: i32 = 1010;
    pub const ntExpressionAssignFinish: i32 = 1011;
    pub const ntSelfFuncCallFinish: i32 = 1012;
    pub const ntArrayFinish: i32 = 1013;
    pub const ntArrayPushFinish: i32 = 1014;
    pub const ntBracketGetKeyFinish: i32 = 1015;
    pub const ntBracketSetKeyLeftFinish: i32 = 1016;
    pub const ntBracketSetKeyRightFinish: i32 = 1017;
    pub const ntFuncParamArrayUnpackFinish: i32 = 1018;
    pub const ntArrayPushSeparatorKeyFinish: i32 = 1019;
    pub const ntArrayPushSeparatorFinish: i32 = 1020;
    pub const ntArrayPushKeyValue: i32 = 1021;
    pub const ntArrayPushArrayUnpackFinish: i32 = 1022;
    pub const ntObjSetPropValueFinish: i32 = 1023;
    pub const ntSwitchEvaluated: i32 = 1024;
    pub const ntUserFuncFinish: i32 = 1025;
    pub const ntTryFinish: i32 = 1026;
    pub const ntThrowFinish: i32 = 1027;
    pub const ntNewFinish: i32 = 1028;
    pub const ntFinallyFinish: i32 = 1029;
    pub const ntCtorReturnInstance: i32 = 1030;
    pub const ntSuperCallFinish: i32 = 1031;
    pub const ntSuperMethodCallFinish: i32 = 1032;
    pub const ntVarDeclFinish: i32 = 1033;
    pub const ntCompoundAssignFinish: i32 = 1034;
    pub const ntTernaryFinish: i32 = 1035;
    pub const ntForOfStart: i32 = 1036;
    pub const ntForOfTick: i32 = 1037;
    pub const ntArrayCallbackTick: i32 = 1038;
    pub const ntArrayCallbackCollect: i32 = 1039;
    pub const ntObjectFinish: i32 = 1040;
    pub const ntObjectEntryFinish: i32 = 1041;
    pub const ntLogicalFinish: i32 = 1042;
    pub const ntLogicalRightFinish: i32 = 1043;
    pub const ntExistsFinish: i32 = 1044;
    pub const ntValueCallFinish: i32 = 1045;
}

/// Машинные коды ошибок из спецификации MSLang.
pub mod error_code {
    pub const ParseError: &str = "ParseError";
    pub const RuntimeError: &str = "RuntimeError";
    pub const NotBoolean: &str = "NotBoolean";
    pub const TypeMismatch: &str = "TypeMismatch";
    pub const UnknownName: &str = "UnknownName";
    pub const NotCallable: &str = "NotCallable";
    pub const DuplicateName: &str = "DuplicateName";
    pub const StepLimit: &str = "StepLimit";
    pub const TimeLimit: &str = "TimeLimit";
    pub const AllocLimit: &str = "AllocLimit";
    pub const Thrown: &str = "Thrown";
}
