//! Stable names and paths in tests/fixtures/typescript-project.
#![allow(dead_code)]

pub const HELPER_FILE: &str = "src/helper.ts";
pub const LAZY_PANEL_FILE: &str = "src/ui/LazyPanel.ts";
pub const HOOK_A_FILE: &str = "src/hooks/useHookA.ts";
pub const HOOK_B_FILE: &str = "src/hooks/useHookB.ts";
pub const TYPE_A_FILE: &str = "src/types/a.ts";
pub const TYPE_B_FILE: &str = "src/types/b.ts";
pub const I18N_EN_FILE: &str = "src/domain/i18n/en.ts";
pub const I18N_INDEX_FILE: &str = "src/domain/i18n/index.ts";

pub const FN_GREET: &str = "greet";
pub const FN_LAZY_PANEL: &str = "LazyPanel";
pub const FN_EVICT_ITEM: &str = "evictItem";
pub const FN_SEND: &str = "send";
pub const FN_ORPHAN_WIDGET: &str = "OrphanWidget";
pub const CLASS_WIDGET: &str = "Widget";
pub const CLASS_INFERENCE_CLIENT: &str = "InferenceClient";
pub const TYPE_BASE_STREAM: &str = "BaseStream";
pub const TYPE_LABEL_FUNC: &str = "LabelFunc";
pub const TYPE_BUTTON_PROPS: &str = "ButtonProps";
pub const TYPE_OPTS: &str = "Opts";

pub const MUTATION_AGGREGATE_FILE: &str = "src/models/MutationAggregate.ts";
pub const TYPE_ERROR_CODE: &str = "ErrorCode";
pub const FIELD_ERROR_CODE: &str = "errorCode";

pub const EXCLUDE_SPEC_FILE: &str = "src/__tests__/fixtureOnly.spec.ts";
pub const FN_FIXTURE_ONLY_HELPER: &str = "fixtureOnlyHelper";
pub const DEFAULT_TEST_EXCLUDE_GLOBS: &[&str] =
    &["**/__tests__/**", "**/*.spec.ts", "**/*.test.ts"];
