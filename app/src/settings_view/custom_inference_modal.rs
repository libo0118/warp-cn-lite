use std::collections::HashMap;
use ::ai::api_keys::{
    CustomEndpoint, CustomEndpointModelMetadata, CustomEndpointSchema,
    validate_custom_endpoint_url,
};
use warp_editor::editor::NavigationKey;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Align, Border, ChildView, Clipped, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox,
    Container, CornerRadius, CrossAxisAlignment, Empty, Expanded, Flex, Hoverable, MainAxisSize,
    MouseStateHandle, ParentElement, Radius, SavePosition, ScrollTarget, ScrollToPositionMode,
    ScrollbarWidth, Shrinkable, Stack, Text,
};
use warpui::fonts::FamilyId;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::units::Pixels;
use warpui::{
    AppContext, Element, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
};

use crate::appearance::{Appearance, AppearanceEvent};
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpNavigationKeys, SingleLineEditorOptions,
    TextOptions,
};
use crate::modal::{Modal, ModalViewState};
use crate::ui_components::icons::Icon;
use crate::view_components::action_button::{ActionButton, DangerSecondaryTheme};
use crate::view_components::dropdown::DropdownEvent;
use crate::view_components::{Dropdown, DropdownItem};

const LABEL_FONT_SIZE: f32 = 12.;
const INPUT_WIDTH: f32 = 480.;
const ENDPOINT_NAME_SCROLL_POSITION_ID: &str = "custom_endpoint_name";
const ENDPOINT_URL_SCROLL_POSITION_ID: &str = "custom_endpoint_url";
const API_KEY_SCROLL_POSITION_ID: &str = "custom_endpoint_api_key";
const ACTIONS_POSITION_ID: &str = "custom_endpoint_actions";

const MODEL_ROW_SPACING: f32 = 16.;
const REMOVE_MODEL_BUTTON_SPACING: f32 = 8.;
const REMOVE_MODEL_BUTTON_COL_WIDTH: f32 = 20.;
const MODAL_SCROLLBAR_WIDTH: f32 = 4.;
// Right margin shared by the scrollable content and the (non-scrollable) actions
// row. It includes the overlayed scrollbar width so the scrollable content's right
// edge (e.g. the remove-model "X" buttons) lines up with the Save/Cancel buttons,
// which have no scrollbar.
const SCROLL_CONTENT_RIGHT_MARGIN: f32 = 24. + MODAL_SCROLLBAR_WIDTH;
const MODEL_INPUT_WIDTH: f32 = (INPUT_WIDTH - MODEL_ROW_SPACING) / 2.;
fn model_row_scroll_position_id(index: usize) -> String {
    format!("custom_endpoint_model_row_{index}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomEndpointModalEvent {
    Close,
    AddEndpoint {
        name: String,
        url: String,
        api_key: String,
        schema: CustomEndpointSchema,
        models: Vec<(String, Option<String>, Option<String>)>,
        model_metadata: HashMap<String, CustomEndpointModelMetadata>,
    },
    SaveEndpoint {
        index: usize,
        name: String,
        url: String,
        api_key: String,
        schema: CustomEndpointSchema,
        models: Vec<(String, Option<String>, Option<String>)>,
        model_metadata: HashMap<String, CustomEndpointModelMetadata>,
    },
    RemoveEndpoint {
        index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomEndpointModalAction {
    Cancel,
    Save,
    AddModel,
    FetchModels,
    ToggleFetchedModel(usize),
    SelectAllFetchedModels,
    ClearFetchedModels,
    ConfirmFetchedModels,
    CloseFetchedModelPicker,
    RemoveModel(usize),
    RemoveEndpoint,
    SetSchema(CustomEndpointSchema),
}

struct ModelRow {
    name_editor: ViewHandle<EditorView>,
    alias_editor: ViewHandle<EditorView>,
    remove_mouse_state: MouseStateHandle,
    config_key: Option<String>,
    reasoning_levels: Vec<String>,
    default_reasoning_level: Option<String>,
    context_window: Option<u32>,
}

struct FetchedModelItem {
    id: String,
    alias: Option<String>,
    reasoning_levels: Vec<String>,
    default_reasoning_level: Option<String>,
    context_window: Option<u32>,
    selected: bool,
    already_added: bool,
    checkbox_mouse_state: MouseStateHandle,
}

struct FetchedModelPickerState {
    items: Vec<FetchedModelItem>,
    search_editor: ViewHandle<EditorView>,
    scroll_state: ClippedScrollStateHandle,
    select_all_mouse_state: MouseStateHandle,
    clear_all_mouse_state: MouseStateHandle,
    back_mouse_state: MouseStateHandle,
    confirm_mouse_state: MouseStateHandle,
}

pub struct CustomEndpointModal {
    endpoint_name_editor: ViewHandle<EditorView>,
    endpoint_url_editor: ViewHandle<EditorView>,
    api_key_editor: ViewHandle<EditorView>,
    schema_dropdown: ViewHandle<Dropdown<CustomEndpointModalAction>>,
    schema: CustomEndpointSchema,
    model_rows: Vec<ModelRow>,
    cancel_button_mouse_state: MouseStateHandle,
    save_button_mouse_state: MouseStateHandle,
    add_model_button_mouse_state: MouseStateHandle,
    fetch_models_button_mouse_state: MouseStateHandle,
    is_fetching_models: bool,
    fetch_models_status: Option<(bool, String)>,
    fetched_model_picker: Option<FetchedModelPickerState>,
    remove_endpoint_button: ViewHandle<ActionButton>,
    editing_index: Option<usize>,
    url_has_error: bool,
    scroll_state: ClippedScrollStateHandle,
}

impl CustomEndpointModal {
    pub fn new(
        endpoint: Option<&CustomEndpoint>,
        editing_index: Option<usize>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        // Editor text colors are snapshotted at construction via
        // `text_colors_override`, so refresh them whenever the theme changes.
        ctx.subscribe_to_model(&Appearance::handle(ctx), |me, _, event, ctx| {
            if let AppearanceEvent::ThemeChanged = event {
                me.update_editor_text_colors(ctx);
            }
        });
        let font_family = Appearance::as_ref(ctx).ui_font_family();
        let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));

        let endpoint_name_text_colors = text_colors.clone();
        let endpoint_name_editor = ctx.add_typed_action_view(move |ctx| {
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_family_override: Some(font_family),
                    text_colors_override: Some(endpoint_name_text_colors.clone()),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("e.g., Zach's external models", ctx);
            if let Some(ep) = endpoint {
                editor.set_buffer_text(&ep.name, ctx);
            }
            editor
        });

        let endpoint_url_text_colors = text_colors.clone();
        let endpoint_url_editor = ctx.add_typed_action_view(move |ctx| {
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_family_override: Some(font_family),
                    text_colors_override: Some(endpoint_url_text_colors.clone()),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("Please include 'https://'", ctx);
            if let Some(ep) = endpoint {
                editor.set_buffer_text(&ep.url, ctx);
            }
            editor
        });

        let api_key_text_colors = text_colors.clone();
        let api_key_editor = ctx.add_typed_action_view(move |ctx| {
            let options = SingleLineEditorOptions {
                is_password: true,
                text: TextOptions {
                    font_family_override: Some(font_family),
                    text_colors_override: Some(api_key_text_colors.clone()),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("e.g., sk-...", ctx);
            if let Some(ep) = endpoint {
                editor.set_buffer_text(&ep.api_key, ctx);
            }
            editor
        });

        let schema = endpoint.map(|endpoint| endpoint.schema).unwrap_or_default();
        let schema_dropdown = ctx.add_typed_action_view(|ctx| {
            let mut dropdown = Dropdown::new(ctx);
            // Render the popup externally on the outermost Stack so it paints
            // after all form content and appears on top.
            dropdown.set_render_popup_externally(true, ctx);
            dropdown.set_match_menu_width_to_top_bar(true, ctx);
            dropdown.set_items(
                [
                    CustomEndpointSchema::OpenaiChatCompletions,
                    CustomEndpointSchema::OpenaiResponses,
                    CustomEndpointSchema::AnthropicMessages,
                ]
                .into_iter()
                .map(|schema| {
                    DropdownItem::new(
                        schema.display_name(),
                        CustomEndpointModalAction::SetSchema(schema),
                    )
                })
                .collect(),
                ctx,
            );
            dropdown
        });
        // Re-render the modal body when the schema dropdown opens or closes so
        // we can add/remove the popup on the outer Stack.
        ctx.subscribe_to_view(&schema_dropdown, |_, _, event, ctx| match event {
            DropdownEvent::ToggleExpanded | DropdownEvent::Close => ctx.notify(),
        });
        schema_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_name(schema.display_name(), ctx);
        });
        let mut model_rows = Vec::new();
        if let Some(ep) = endpoint {
            for model in &ep.models {
                let mut row = Self::create_model_row(
                    Some(&model.name),
                    model.alias.as_deref(),
                    Some(model.config_key.clone()),
                    font_family,
                    &text_colors,
                    ctx,
                );
                row.reasoning_levels = model.reasoning_levels.clone();
                row.default_reasoning_level = model.default_reasoning_level.clone();
                row.context_window = model.context_window;
                model_rows.push(row);
            }
        }
        if model_rows.is_empty() {
            model_rows.push(Self::create_model_row(
                None,
                None,
                None,
                font_family,
                &text_colors,
                ctx,
            ));
        }

        ctx.subscribe_to_view(&endpoint_name_editor, |me, _, event, ctx| {
            me.handle_endpoint_name_event(event, ctx);
        });
        ctx.subscribe_to_view(&endpoint_url_editor, |me, _, event, ctx| {
            me.handle_endpoint_url_event(event, ctx);
        });
        // Validate initial URL (if any) so the error state is accurate on open.
        let initial_url = endpoint_url_editor.as_ref(ctx).buffer_text(ctx);
        let url_has_error = !initial_url.trim().is_empty() && validate_url(&initial_url).is_err();
        ctx.subscribe_to_view(&api_key_editor, |me, _, event, ctx| {
            me.handle_api_key_event(event, ctx);
        });
        for row in &model_rows {
            let name_editor = row.name_editor.clone();
            ctx.subscribe_to_view(&name_editor, |me, editor, event, ctx| {
                me.handle_model_editor_event(&editor, event, ctx);
            });
            let alias_editor = row.alias_editor.clone();
            ctx.subscribe_to_view(&alias_editor, |me, editor, event, ctx| {
                me.handle_model_editor_event(&editor, event, ctx);
            });
        }
        let remove_endpoint_button = ctx.add_typed_action_view(|_| {
            ActionButton::new("删除供应商", DangerSecondaryTheme)
                .with_icon(Icon::Trash)
                .on_click(|ctx| {
                    ctx.dispatch_typed_action(CustomEndpointModalAction::RemoveEndpoint);
                })
        });

        Self {
            endpoint_name_editor,
            endpoint_url_editor,
            api_key_editor,
            schema_dropdown,
            schema,
            model_rows,
            cancel_button_mouse_state: Default::default(),
            save_button_mouse_state: Default::default(),
            add_model_button_mouse_state: Default::default(),
            fetch_models_button_mouse_state: Default::default(),
            is_fetching_models: false,
            fetch_models_status: None,
            fetched_model_picker: None,
            remove_endpoint_button,
            editing_index,
            url_has_error,
            scroll_state: Default::default(),
        }
    }

    fn create_model_row(
        name: Option<&str>,
        alias: Option<&str>,
        config_key: Option<String>,
        font_family: FamilyId,
        text_colors: &crate::editor::TextColors,
        ctx: &mut ViewContext<Self>,
    ) -> ModelRow {
        let tc = text_colors.clone();
        let name_editor = ctx.add_typed_action_view(move |ctx| {
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_family_override: Some(font_family),
                    text_colors_override: Some(tc.clone()),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("e.g., GLM-5-FP8", ctx);
            if let Some(n) = name {
                editor.set_buffer_text(n, ctx);
            }
            editor
        });

        let tc = text_colors.clone();
        let alias_editor = ctx.add_typed_action_view(move |ctx| {
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_family_override: Some(font_family),
                    text_colors_override: Some(tc.clone()),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("e.g., GLM-5", ctx);
            if let Some(a) = alias {
                editor.set_buffer_text(a, ctx);
            }
            editor
        });

        ModelRow {
            name_editor,
            alias_editor,
            remove_mouse_state: Default::default(),
            config_key,
            reasoning_levels: Vec::new(),
            default_reasoning_level: None,
            context_window: None,
        }
    }

    pub fn prefill(
        &mut self,
        endpoint: Option<&CustomEndpoint>,
        editing_index: Option<usize>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.editing_index = editing_index;
        self.scroll_state = Default::default();
        self.is_fetching_models = false;
        self.fetch_models_status = None;
        self.fetched_model_picker = None;
        self.endpoint_name_editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(endpoint.map(|e| e.name.as_str()).unwrap_or(""), ctx);
        });
        self.endpoint_url_editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(endpoint.map(|e| e.url.as_str()).unwrap_or(""), ctx);
        });
        let url = self.endpoint_url_editor.as_ref(ctx).buffer_text(ctx);
        self.url_has_error = !url.trim().is_empty() && validate_url(&url).is_err();
        self.api_key_editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(endpoint.map(|e| e.api_key.as_str()).unwrap_or(""), ctx);
        });
        self.schema_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_name(
                endpoint
                    .map(|endpoint| endpoint.schema)
                    .unwrap_or_default()
                    .display_name(),
                ctx,
            );
        });
        self.schema = endpoint.map(|endpoint| endpoint.schema).unwrap_or_default();
        // Rebuild model rows
        // Old model row editors will be dropped with the modal body
        self.model_rows.clear();
        let font_family = Appearance::as_ref(ctx).ui_font_family();
        let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
        if let Some(ep) = endpoint {
            for model in &ep.models {
                self.model_rows.push(Self::create_model_row(
                    Some(&model.name),
                    model.alias.as_deref(),
                    Some(model.config_key.clone()),
                    font_family,
                    &text_colors,
                    ctx,
                ));
            }
        }
        if self.model_rows.is_empty() {
            self.model_rows.push(Self::create_model_row(
                None,
                None,
                None,
                font_family,
                &text_colors,
                ctx,
            ));
        }
        for row in &self.model_rows {
            let name_editor = row.name_editor.clone();
            ctx.subscribe_to_view(&name_editor, |me, editor, event, ctx| {
                me.handle_model_editor_event(&editor, event, ctx);
            });
            let alias_editor = row.alias_editor.clone();
            ctx.subscribe_to_view(&alias_editor, |me, editor, event, ctx| {
                me.handle_model_editor_event(&editor, event, ctx);
            });
        }
    }

    pub fn on_open(&mut self, ctx: &mut ViewContext<Self>) {
        self.scroll_state.scroll_to(Pixels::zero());
        self.focus_editor(&self.endpoint_name_editor, ctx);
    }

    pub fn on_close(&mut self, ctx: &mut ViewContext<Self>) {
        self.is_fetching_models = false;
        self.fetch_models_status = None;
        self.fetched_model_picker = None;
        self.endpoint_name_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        self.endpoint_url_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        self.api_key_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        for row in &self.model_rows {
            row.name_editor.update(ctx, |editor, ctx| {
                editor.clear_buffer_and_reset_undo_stack(ctx);
            });
            row.alias_editor.update(ctx, |editor, ctx| {
                editor.clear_buffer_and_reset_undo_stack(ctx);
            });
        }
    }

    /// Re-applies theme-derived text colors to every editor in the modal.
    /// Called on appearance changes since editors only snapshot their text
    /// colors at construction.
    fn update_editor_text_colors(&mut self, ctx: &mut ViewContext<Self>) {
        let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
        let mut editors = vec![
            self.endpoint_name_editor.clone(),
            self.endpoint_url_editor.clone(),
            self.api_key_editor.clone(),
        ];
        for row in &self.model_rows {
            editors.push(row.name_editor.clone());
            editors.push(row.alias_editor.clone());
        }
        for editor in editors {
            let colors = text_colors.clone();
            editor.update(ctx, move |editor, ctx| {
                editor.set_text_colors(colors, ctx);
            });
        }
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        self.validate_url_field(ctx);
        if !self.is_valid(ctx) {
            return;
        }
        let name = self.endpoint_name_editor.as_ref(ctx).buffer_text(ctx);
        let url = self.endpoint_url_editor.as_ref(ctx).buffer_text(ctx);
        let api_key = self.api_key_editor.as_ref(ctx).buffer_text(ctx);
        let schema = self.selected_schema(ctx);
        let mut model_metadata = HashMap::new();
        let models: Vec<(String, Option<String>, Option<String>)> = self
            .model_rows
            .iter()
            .filter_map(|row| {
                let name = row.name_editor.as_ref(ctx).buffer_text(ctx);
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    return None;
                }
                let alias = row.alias_editor.as_ref(ctx).buffer_text(ctx);
                let alias_opt = if alias.trim().is_empty() {
                    None
                } else {
                    Some(alias)
                };
                if !row.reasoning_levels.is_empty() || row.context_window.is_some() {
                    model_metadata.insert(
                        trimmed.to_string(),
                        CustomEndpointModelMetadata {
                            reasoning_levels: row.reasoning_levels.clone(),
                            default_reasoning_level: row.default_reasoning_level.clone(),
                            context_window: row.context_window,
                        },
                    );
                }
                Some((name, alias_opt, row.config_key.clone()))
            })
            .collect();
        if let Some(index) = self.editing_index {
            ctx.emit(CustomEndpointModalEvent::SaveEndpoint {
                index,
                name,
                url,
                api_key,
                schema,
                models,
                model_metadata,
            });
        } else {
            ctx.emit(CustomEndpointModalEvent::AddEndpoint {
                name,
                url,
                api_key,
                schema,
                models,
                model_metadata,
            });
        }
    }

    /// Returns the schema currently selected in the dropdown.
    ///
    /// The schema dropdown renders its popup externally (see
    /// `set_render_popup_externally`), so the selection action does not bubble
    /// through the dropdown to update `self.schema` via `SetSchema`. Read the
    /// dropdown's mirrored selection directly instead, falling back to the
    /// last known schema.
    fn selected_schema(&self, ctx: &AppContext) -> CustomEndpointSchema {
        match self.schema_dropdown.as_ref(ctx).selected_action() {
            Some(CustomEndpointModalAction::SetSchema(schema)) => schema,
            _ => self.schema,
        }
    }

    fn cancel(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(CustomEndpointModalEvent::Close);
    }

    fn add_model(&mut self, ctx: &mut ViewContext<Self>) {
        let font_family = Appearance::as_ref(ctx).ui_font_family();
        let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
        let row = Self::create_model_row(None, None, None, font_family, &text_colors, ctx);
        // Subscribe to the new editors
        let name_editor = row.name_editor.clone();
        ctx.subscribe_to_view(&name_editor, |me, editor, event, ctx| {
            me.handle_model_editor_event(&editor, event, ctx);
        });
        let alias_editor = row.alias_editor.clone();
        ctx.subscribe_to_view(&alias_editor, |me, editor, event, ctx| {
            me.handle_model_editor_event(&editor, event, ctx);
        });
        self.model_rows.push(row);
        // ClippedScrollable clamps this to its true maximum after laying out the new row.
        // Until the form overflows, that maximum remains zero and the modal grows naturally.
        self.scroll_state.scroll_to(Pixels::new(f32::MAX));
        ctx.notify();
    }

    fn fetch_models(&mut self, ctx: &mut ViewContext<Self>) {
        if self.is_fetching_models {
            return;
        }
        let url = self.endpoint_url_editor.as_ref(ctx).buffer_text(ctx);
        let api_key = self.api_key_editor.as_ref(ctx).buffer_text(ctx);
        if url.trim().is_empty() || api_key.trim().is_empty() {
            self.fetch_models_status =
                Some((true, "请先填写 Endpoint URL 和 API key".to_string()));
            ctx.notify();
            return;
        }
        self.validate_url_field(ctx);
        if self.url_has_error {
            self.fetch_models_status = Some((true, "Endpoint URL 格式不正确".to_string()));
            ctx.notify();
            return;
        }
        let is_anthropic = matches!(
            self.selected_schema(ctx),
            CustomEndpointSchema::AnthropicMessages
        );
        self.is_fetching_models = true;
        self.fetch_models_status = Some((false, "正在从接口获取模型列表...".to_string()));
        ctx.notify();

        #[cfg(feature = "direct_llm_backend")]
        {
            let _ = ctx.spawn(
                async_compat::Compat::new(async move {
                    crate::server::direct_backend::model_catalog::fetch_models_for_custom_endpoint(
                        &url,
                        &api_key,
                        is_anthropic,
                    )
                    .await
                }),
                Self::handle_fetched_models,
            );
        }
        #[cfg(not(feature = "direct_llm_backend"))]
        {
            let _ = is_anthropic;
            self.is_fetching_models = false;
            self.fetch_models_status = Some((true, "当前构建未启用直连后端".to_string()));
            ctx.notify();
        }
    }

    #[cfg(feature = "direct_llm_backend")]
    fn handle_fetched_models(
        &mut self,
        result: anyhow::Result<Vec<crate::server::direct_backend::model_catalog::FetchedCustomModel>>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.is_fetching_models = false;
        match result {
            Ok(models) => {
                let existing: std::collections::HashSet<String> = self
                    .model_rows
                    .iter()
                    .map(|r| r.name_editor.as_ref(ctx).buffer_text(ctx).trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();

                let font_family = Appearance::as_ref(ctx).ui_font_family();
                let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
                let search_editor = ctx.add_typed_action_view(move |ctx| {
                    let options = SingleLineEditorOptions {
                        text: TextOptions {
                            font_family_override: Some(font_family),
                            text_colors_override: Some(text_colors),
                            ..Default::default()
                        },
                        propagate_and_no_op_vertical_navigation_keys:
                            PropagateAndNoOpNavigationKeys::Always,
                        ..Default::default()
                    };
                    let mut editor = EditorView::single_line(options, ctx);
                    editor.set_placeholder_text("搜索模型名（如 claude / gpt / gemini）...", ctx);
                    editor
                });
                ctx.subscribe_to_view(&search_editor, |me, _, event, ctx| match event {
                    EditorEvent::Edited(_) => {
                        if let Some(picker) = &me.fetched_model_picker {
                            picker.scroll_state.scroll_to(Pixels::zero());
                        }
                        ctx.notify();
                    }
                    EditorEvent::Escape => {
                        me.fetched_model_picker = None;
                        ctx.notify();
                    }
                    _ => {}
                });

                let items: Vec<FetchedModelItem> = models
                    .into_iter()
                    .map(|m| {
                        let already_added = existing.contains(&m.id);
                        FetchedModelItem {
                            id: m.id,
                            alias: m.alias,
                            reasoning_levels: m.reasoning_levels,
                            default_reasoning_level: m.default_reasoning_level,
                            context_window: m.context_window,
                            selected: already_added,
                            already_added,
                            checkbox_mouse_state: Default::default(),
                        }
                    })
                    .collect();

                let focus_handle = search_editor.clone();
                self.fetched_model_picker = Some(FetchedModelPickerState {
                    items,
                    search_editor,
                    scroll_state: Default::default(),
                    select_all_mouse_state: Default::default(),
                    clear_all_mouse_state: Default::default(),
                    back_mouse_state: Default::default(),
                    confirm_mouse_state: Default::default(),
                });
                self.fetch_models_status = None;
                ctx.focus(&focus_handle);
            }
            Err(err) => {
                self.fetch_models_status = Some((true, format!("获取失败: {err}")));
            }
        }
        ctx.notify();
    }

    fn filtered_fetched_model_indices(
        picker: &FetchedModelPickerState,
        app: &AppContext,
    ) -> Vec<usize> {
        let query = picker
            .search_editor
            .as_ref(app)
            .buffer_text(app)
            .trim()
            .to_lowercase();
        picker
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if query.is_empty() {
                    return true;
                }
                item.id.to_lowercase().contains(&query)
                    || item
                        .alias
                        .as_deref()
                        .is_some_and(|a| a.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn toggle_fetched_model(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        if let Some(picker) = &mut self.fetched_model_picker
            && let Some(item) = picker.items.get_mut(index)
        {
            item.selected = !item.selected;
            ctx.notify();
        }
    }

    fn select_all_filtered_fetched_models(&mut self, ctx: &mut ViewContext<Self>) {
        let indices = match &self.fetched_model_picker {
            Some(picker) => Self::filtered_fetched_model_indices(picker, ctx),
            None => return,
        };
        if let Some(picker) = &mut self.fetched_model_picker {
            for idx in indices {
                if let Some(item) = picker.items.get_mut(idx) {
                    item.selected = true;
                }
            }
            ctx.notify();
        }
    }

    fn clear_fetched_models_selection(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(picker) = &mut self.fetched_model_picker {
            for item in &mut picker.items {
                item.selected = false;
            }
            ctx.notify();
        }
    }

    fn confirm_fetched_models(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(picker) = self.fetched_model_picker.take() else {
            return;
        };
        let fetched_ids: std::collections::HashSet<String> =
            picker.items.iter().map(|item| item.id.clone()).collect();
        let selected_ids: std::collections::HashSet<String> = picker
            .items
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.id.clone())
            .collect();

        let fetched_meta: HashMap<String, (Vec<String>, Option<String>, Option<u32>)> = picker
            .items
            .iter()
            .map(|item| {
                (
                    item.id.clone(),
                    (
                        item.reasoning_levels.clone(),
                        item.default_reasoning_level.clone(),
                        item.context_window,
                    ),
                )
            })
            .collect();

        // Keep manually entered rows (not in fetched list) and still-selected existing rows
        // so custom aliases and config_key UUIDs are preserved, while refreshing server metadata.
        let mut kept_existing_ids = std::collections::HashSet::new();
        self.model_rows.retain_mut(|row| {
            let name = row.name_editor.as_ref(ctx).buffer_text(ctx).trim().to_string();
            if name.is_empty() {
                return false;
            }
            let keep = !fetched_ids.contains(&name) || selected_ids.contains(&name);
            if keep {
                if let Some((levels, default_level, cw)) = fetched_meta.get(&name) {
                    if !levels.is_empty() {
                        row.reasoning_levels = levels.clone();
                    }
                    if default_level.is_some() {
                        row.default_reasoning_level = default_level.clone();
                    }
                    if cw.is_some() {
                        row.context_window = *cw;
                    }
                }
                kept_existing_ids.insert(name);
            }
            keep
        });

        let font_family = Appearance::as_ref(ctx).ui_font_family();
        let text_colors = crate::settings_view::editor_text_colors(Appearance::as_ref(ctx));
        for item in picker.items {
            if item.selected && kept_existing_ids.insert(item.id.clone()) {
                let mut row = Self::create_model_row(
                    Some(item.id.as_str()),
                    item.alias.as_deref(),
                    None,
                    font_family,
                    &text_colors,
                    ctx,
                );
                row.reasoning_levels = item.reasoning_levels;
                row.default_reasoning_level = item.default_reasoning_level;
                row.context_window = item.context_window;
                let name_editor = row.name_editor.clone();
                ctx.subscribe_to_view(&name_editor, |me, editor, event, ctx| {
                    me.handle_model_editor_event(&editor, event, ctx);
                });
                let alias_editor = row.alias_editor.clone();
                ctx.subscribe_to_view(&alias_editor, |me, editor, event, ctx| {
                    me.handle_model_editor_event(&editor, event, ctx);
                });
                self.model_rows.push(row);
            }
        }
        let enabled_total = self.model_rows.len();
        if self.model_rows.is_empty() {
            self.model_rows.push(Self::create_model_row(
                None,
                None,
                None,
                font_family,
                &text_colors,
                ctx,
            ));
        }
        self.fetch_models_status = Some((
            false,
            format!("当前已勾选 {enabled_total} 个启用模型，记得点击右下角保存"),
        ));
        ctx.notify();
    }

    fn render_fetched_model_picker(
        &self,
        picker: &FetchedModelPickerState,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let font_family = appearance.ui_font_family();
        let active_color = theme.active_ui_text_color().into();
        let muted_color = theme.nonactive_ui_text_color().into();

        let total_count = picker.items.len();
        let selected_count = picker.items.iter().filter(|item| item.selected).count();
        let filtered_indices = Self::filtered_fetched_model_indices(picker, app);
        let filtered_count = filtered_indices.len();

        let small_btn_style = UiComponentStyles {
            font_size: Some(12.),
            padding: Some(Coords::uniform(4.).left(8.).right(8.)),
            ..Default::default()
        };
        let action_btn_style = UiComponentStyles {
            font_size: Some(14.),
            padding: Some(Coords::uniform(8.).left(12.).right(12.)),
            ..Default::default()
        };

        let header = Text::new(
            format!("勾选要启用的模型（已选 {selected_count} / 共 {total_count}）"),
            font_family,
            14.,
        )
        .with_color(active_color)
        .finish();

        let search_input = appearance
            .ui_builder()
            .text_input(picker.search_editor.clone())
            .with_style(UiComponentStyles {
                width: Some(INPUT_WIDTH),
                ..Default::default()
            })
            .build()
            .finish();

        let select_all_btn = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                picker.select_all_mouse_state.clone(),
            )
            .with_text_label("全选当前".to_string())
            .with_style(small_btn_style)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::SelectAllFetchedModels);
            })
            .finish();

        let clear_btn = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                picker.clear_all_mouse_state.clone(),
            )
            .with_text_label("清空已选".to_string())
            .with_style(small_btn_style)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::ClearFetchedModels);
            })
            .finish();

        let toolbar = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(select_all_btn)
            .with_child(clear_btn)
            .with_child(Expanded::new(1., Empty::new().finish()).finish())
            .with_child(
                Text::new(format!("匹配 {filtered_count} 项"), font_family, 12.)
                    .with_color(muted_color)
                    .finish(),
            )
            .finish();

        let mut list_col = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        if filtered_indices.is_empty() {
            list_col.add_child(
                Container::new(
                    Text::new("没有匹配的模型", font_family, 13.)
                        .with_color(muted_color)
                        .finish(),
                )
                .with_padding_top(16.)
                .with_padding_bottom(16.)
                .finish(),
            );
        } else {
            let accent_fill = theme.accent();
            let check_icon_color: warp_core::ui::theme::Fill = theme.background().into();
            let outline_fill = theme.outline();
            let row_highlight = internal_colors::fg_overlay_1(theme);

            for idx in filtered_indices {
                let item = &picker.items[idx];
                let is_selected = item.selected;
                let primary_text = item
                    .alias
                    .clone()
                    .unwrap_or_else(|| item.id.clone());
                let secondary_text = {
                    let mut parts = Vec::new();
                    if item.alias.is_some() {
                        parts.push(format!("({})", item.id));
                    }
                    if !item.reasoning_levels.is_empty() {
                        let levels_str = item
                            .reasoning_levels
                            .iter()
                            .map(|l| crate::ai::llms::format_reasoning_level_short(l))
                            .collect::<Vec<_>>()
                            .join("/");
                        parts.push(format!("思考:{levels_str}"));
                    }
                    if item.already_added && item.selected {
                        parts.push("[已启用]".to_string());
                    }
                    parts.join("  ")
                };

                let row_el = Hoverable::new(item.checkbox_mouse_state.clone(), move |state| {
                    let check_box = if is_selected {
                        ConstrainedBox::new(
                            Container::new(
                                Align::new(
                                    ConstrainedBox::new(
                                        Icon::Check
                                            .to_warpui_icon(check_icon_color)
                                            .finish(),
                                    )
                                    .with_width(10.)
                                    .with_height(10.)
                                    .finish(),
                                )
                                .finish(),
                            )
                            .with_background(accent_fill)
                            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(3.)))
                            .finish(),
                        )
                        .with_width(14.)
                        .with_height(14.)
                        .finish()
                    } else {
                        ConstrainedBox::new(
                            Container::new(Empty::new().finish())
                                .with_border(Border::all(1.).with_border_fill(outline_fill))
                                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(3.)))
                                .finish(),
                        )
                        .with_width(14.)
                        .with_height(14.)
                        .finish()
                    };

                    let mut text_row = Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(6.)
                        .with_child(
                            Text::new(primary_text.clone(), font_family, 13.)
                                .with_color(active_color)
                                .finish(),
                        );
                    if !secondary_text.is_empty() {
                        text_row = text_row.with_child(
                            Text::new(secondary_text.clone(), font_family, 12.)
                                .with_color(muted_color)
                                .finish(),
                        );
                    }

                    let mut row_container = Container::new(
                        Flex::row()
                            .with_main_axis_size(MainAxisSize::Max)
                            .with_cross_axis_alignment(CrossAxisAlignment::Center)
                            .with_spacing(10.)
                            .with_child(check_box)
                            .with_child(
                                Shrinkable::new(1., Clipped::new(text_row.finish()).finish())
                                    .finish(),
                            )
                            .finish(),
                    )
                    .with_vertical_padding(6.)
                    .with_horizontal_padding(8.)
                    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));

                    if is_selected || state.is_hovered() {
                        row_container = row_container.with_background(row_highlight);
                    }
                    row_container.finish()
                })
                .with_cursor(warpui::prelude::Cursor::PointingHand)
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(CustomEndpointModalAction::ToggleFetchedModel(idx));
                })
                .finish();

                list_col.add_child(row_el);
            }
        }

        let scrollable = ClippedScrollable::vertical(
            picker.scroll_state.clone(),
            list_col.finish(),
            ScrollbarWidth::Custom(MODAL_SCROLLBAR_WIDTH),
            warpui::elements::Fill::Solid(muted_color),
            warpui::elements::Fill::Solid(active_color),
            warpui::elements::Fill::None,
        )
        .with_overlayed_scrollbar()
        .with_padding_start(0.)
        .with_padding_end(0.)
        .finish();

        let list_scroll = Container::new(
            Clipped::new(
                ConstrainedBox::new(scrollable)
                    .with_width(INPUT_WIDTH - 14.)
                    .with_height(280.)
                    .finish(),
            )
            .finish(),
        )
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .with_padding_left(4.)
        .with_padding_right(8.)
        .with_padding_top(4.)
        .with_padding_bottom(4.)
        .finish();

        let back_btn = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, picker.back_mouse_state.clone())
            .with_text_label("返回".to_string())
            .with_style(action_btn_style)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::CloseFetchedModelPicker);
            })
            .finish();

        let confirm_builder = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, picker.confirm_mouse_state.clone())
            .with_text_label(format!("确认选择 ({selected_count})"))
            .with_style(action_btn_style);
        let confirm_btn = confirm_builder
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::ConfirmFetchedModels);
            })
            .finish();

        let bottom_row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(back_btn)
            .with_child(Expanded::new(1., Empty::new().finish()).finish())
            .with_child(confirm_btn)
            .finish();

        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(Container::new(header).with_margin_bottom(12.).finish())
                .with_child(Container::new(search_input).with_margin_bottom(10.).finish())
                .with_child(Container::new(toolbar).with_margin_bottom(10.).finish())
                .with_child(Container::new(list_scroll).with_margin_bottom(16.).finish())
                .with_child(bottom_row)
                .finish(),
        )
        .with_margin_right(SCROLL_CONTENT_RIGHT_MARGIN)
        .finish()
    }

    fn remove_model(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        if index < self.model_rows.len() {
            let _row = self.model_rows.remove(index);
            ctx.notify();
        }
    }

    fn is_valid(&self, app: &AppContext) -> bool {
        let name = self.endpoint_name_editor.as_ref(app).buffer_text(app);
        let url = self.endpoint_url_editor.as_ref(app).buffer_text(app);
        let api_key = self.api_key_editor.as_ref(app).buffer_text(app);
        let has_models = self.model_rows.iter().any(|row| {
            !row.name_editor
                .as_ref(app)
                .buffer_text(app)
                .trim()
                .is_empty()
        });
        is_endpoint_form_valid(&name, &url, &api_key, has_models)
    }

    fn focus_editor(&self, editor: &ViewHandle<EditorView>, ctx: &mut ViewContext<Self>) {
        ctx.focus(editor);
        let position_id = if self.endpoint_name_editor == *editor {
            Some(ENDPOINT_NAME_SCROLL_POSITION_ID.to_string())
        } else if self.endpoint_url_editor == *editor {
            Some(ENDPOINT_URL_SCROLL_POSITION_ID.to_string())
        } else if self.api_key_editor == *editor {
            Some(API_KEY_SCROLL_POSITION_ID.to_string())
        } else {
            self.model_rows
                .iter()
                .position(|row| row.name_editor == *editor || row.alias_editor == *editor)
                .map(model_row_scroll_position_id)
        };
        if let Some(position_id) = position_id {
            self.scroll_state.scroll_to_position(ScrollTarget {
                position_id,
                mode: ScrollToPositionMode::FullyIntoView,
            });
            ctx.notify();
        }
    }

    fn focus_next_editor(&self, current: &ViewHandle<EditorView>, ctx: &mut ViewContext<Self>) {
        let mut editors: Vec<&ViewHandle<EditorView>> = vec![
            &self.endpoint_name_editor,
            &self.endpoint_url_editor,
            &self.api_key_editor,
        ];
        for row in &self.model_rows {
            editors.push(&row.name_editor);
            editors.push(&row.alias_editor);
        }
        if let Some(pos) = editors.iter().position(|e| *e == current) {
            let next = (pos + 1) % editors.len();
            self.focus_editor(editors[next], ctx);
        }
    }

    fn focus_prev_editor(&self, current: &ViewHandle<EditorView>, ctx: &mut ViewContext<Self>) {
        let mut editors: Vec<&ViewHandle<EditorView>> = vec![
            &self.endpoint_name_editor,
            &self.endpoint_url_editor,
            &self.api_key_editor,
        ];
        for row in &self.model_rows {
            editors.push(&row.name_editor);
            editors.push(&row.alias_editor);
        }
        if let Some(pos) = editors.iter().position(|e| *e == current) {
            let prev = if pos == 0 { editors.len() - 1 } else { pos - 1 };
            self.focus_editor(editors[prev], ctx);
        }
    }

    fn handle_endpoint_name_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Navigate(NavigationKey::Tab) => {
                self.focus_editor(&self.endpoint_url_editor, ctx);
            }
            EditorEvent::Navigate(NavigationKey::ShiftTab) => {
                self.focus_prev_editor(&self.endpoint_name_editor, ctx);
            }
            EditorEvent::Enter => {
                self.focus_editor(&self.endpoint_url_editor, ctx);
            }
            EditorEvent::Escape => {
                self.cancel(ctx);
            }
            EditorEvent::Edited(_) => {
                ctx.notify();
            }
            _ => {}
        }
    }

    fn handle_endpoint_url_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Navigate(NavigationKey::Tab) => {
                self.validate_url_field(ctx);
                self.focus_editor(&self.api_key_editor, ctx);
            }
            EditorEvent::Navigate(NavigationKey::ShiftTab) => {
                self.validate_url_field(ctx);
                self.focus_editor(&self.endpoint_name_editor, ctx);
            }
            EditorEvent::Enter => {
                self.validate_url_field(ctx);
                self.focus_editor(&self.api_key_editor, ctx);
            }
            EditorEvent::Escape => {
                self.cancel(ctx);
            }
            EditorEvent::Edited(_) => {
                if !self.validate_url_field(ctx) {
                    ctx.notify();
                }
            }
            _ => {}
        }
    }

    fn validate_url_field(&mut self, ctx: &mut ViewContext<Self>) -> bool {
        let url = self.endpoint_url_editor.as_ref(ctx).buffer_text(ctx);
        let had_error = self.url_has_error;
        self.url_has_error = !url.trim().is_empty() && validate_url(&url).is_err();
        let changed = self.url_has_error != had_error;
        if changed {
            ctx.notify();
        }
        changed
    }

    fn handle_api_key_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Navigate(NavigationKey::Tab) => {
                if let Some(first_row) = self.model_rows.first() {
                    self.focus_editor(&first_row.name_editor, ctx);
                }
            }
            EditorEvent::Navigate(NavigationKey::ShiftTab) => {
                self.focus_editor(&self.endpoint_url_editor, ctx);
            }
            EditorEvent::Enter => {
                if let Some(first_row) = self.model_rows.first() {
                    self.focus_editor(&first_row.name_editor, ctx);
                }
            }
            EditorEvent::Escape => {
                self.cancel(ctx);
            }
            EditorEvent::Edited(_) => {
                ctx.notify();
            }
            _ => {}
        }
    }

    fn handle_model_editor_event(
        &mut self,
        editor: &ViewHandle<EditorView>,
        event: &EditorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            EditorEvent::Navigate(NavigationKey::Tab) | EditorEvent::Enter => {
                self.focus_next_editor(editor, ctx);
            }
            EditorEvent::Navigate(NavigationKey::ShiftTab) => {
                self.focus_prev_editor(editor, ctx);
            }
            EditorEvent::Escape => {
                self.cancel(ctx);
            }
            EditorEvent::Edited(_) => {
                ctx.notify();
            }
            _ => {}
        }
    }
}

impl Entity for CustomEndpointModal {
    type Event = CustomEndpointModalEvent;
}

impl View for CustomEndpointModal {
    fn ui_name() -> &'static str {
        "CustomEndpointModal"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        if let Some(ref picker) = self.fetched_model_picker {
            return self.render_fetched_model_picker(picker, app);
        }
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();

        let is_valid = self.is_valid(app);
        let is_editing = self.editing_index.is_some();

        let label_font_family = appearance.ui_font_family();
        let label_text_color = theme.active_ui_text_color().into();
        let label = move |text: &'static str| {
            Text::new(text, label_font_family, LABEL_FONT_SIZE)
                .with_color(label_text_color)
                .finish()
        };

        let input_style = UiComponentStyles {
            width: Some(INPUT_WIDTH),
            ..Default::default()
        };
        let button_style = UiComponentStyles {
            font_size: Some(14.),
            padding: Some(Coords::uniform(8.).left(12.).right(12.)),
            ..Default::default()
        };

        let mut column = Flex::column();

        // Description
        column.add_child(
            Container::new(
                Text::new(
                    warp_i18n::t!("settings-platform-custom-endpoint-description"),
                    appearance.ui_font_family(),
                    LABEL_FONT_SIZE,
                )
                .with_color(theme.nonactive_ui_text_color().into())
                .soft_wrap(true)
                .finish(),
            )
            .with_margin_bottom(16.)
            .finish(),
        );
        // Request/response protocol
        column.add_child(
            Container::new(label("接口协议"))
                .with_margin_bottom(4.)
                .finish(),
        );
        column.add_child(
            Container::new(ChildView::new(&self.schema_dropdown).finish())
                .with_margin_bottom(16.)
                .finish(),
        );

        // Endpoint name
        column.add_child(
            Container::new(label("供应商名称"))
                .with_margin_bottom(4.)
                .finish(),
        );
        column.add_child(
            SavePosition::new(
                Container::new(
                    appearance
                        .ui_builder()
                        .text_input(self.endpoint_name_editor.clone())
                        .with_style(input_style)
                        .build()
                        .finish(),
                )
                .with_margin_bottom(16.)
                .finish(),
                ENDPOINT_NAME_SCROLL_POSITION_ID,
            )
            .finish(),
        );

        // Endpoint URL
        column.add_child(
            Container::new(label("接口地址 (Base URL)"))
                .with_margin_bottom(4.)
                .finish(),
        );
        let url_border_fill = if self.url_has_error {
            theme.ui_error_color().into()
        } else {
            theme.outline()
        };
        column.add_child(
            SavePosition::new(
                Container::new(
                    appearance
                        .ui_builder()
                        .text_input(self.endpoint_url_editor.clone())
                        .with_style(input_style)
                        .build()
                        .finish(),
                )
                .with_border(Border::all(1.).with_border_fill(url_border_fill))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .with_margin_bottom(16.)
                .finish(),
                ENDPOINT_URL_SCROLL_POSITION_ID,
            )
            .finish(),
        );

        // API key
        column.add_child(
            Container::new(label("API 密钥"))
                .with_margin_bottom(4.)
                .finish(),
        );
        column.add_child(
            SavePosition::new(
                Container::new(
                    appearance
                        .ui_builder()
                        .text_input(self.api_key_editor.clone())
                        .with_style(input_style)
                        .build()
                        .finish(),
                )
                .with_margin_bottom(16.)
                .finish(),
                API_KEY_SCROLL_POSITION_ID,
            )
            .finish(),
        );

        // Model rows
        let has_remove_model_button = self.model_rows.len() > 1;
        let mut model_labels = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(REMOVE_MODEL_BUTTON_SPACING)
            .with_child(
                Flex::row()
                    .with_spacing(MODEL_ROW_SPACING)
                    .with_child(
                        ConstrainedBox::new(label("模型 ID"))
                            .with_width(MODEL_INPUT_WIDTH)
                            .finish(),
                    )
                    .with_child(
                        ConstrainedBox::new(label("显示名称（可选，留空用模型 ID）"))
                            .with_width(MODEL_INPUT_WIDTH)
                            .finish(),
                    )
                    .finish(),
            );
        if has_remove_model_button {
            model_labels.add_child(
                ConstrainedBox::new(Empty::new().finish())
                    .with_width(REMOVE_MODEL_BUTTON_COL_WIDTH)
                    .finish(),
            );
        }

        // Model column labels
        column.add_child(
            Container::new(model_labels.finish())
                .with_margin_bottom(4.)
                .finish(),
        );

        for (i, row) in self.model_rows.iter().enumerate() {
            let name_input = appearance
                .ui_builder()
                .text_input(row.name_editor.clone())
                .with_style(UiComponentStyles {
                    width: Some(MODEL_INPUT_WIDTH),
                    ..Default::default()
                })
                .build()
                .finish();

            let alias_input = appearance
                .ui_builder()
                .text_input(row.alias_editor.clone())
                .with_style(UiComponentStyles {
                    width: Some(MODEL_INPUT_WIDTH),
                    ..Default::default()
                })
                .build()
                .finish();

            let remove_button = if self.model_rows.len() > 1 {
                appearance
                    .ui_builder()
                    .close_button(20., row.remove_mouse_state.clone())
                    .build()
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(CustomEndpointModalAction::RemoveModel(i));
                    })
                    .finish()
            } else {
                Empty::new().finish()
            };
            let model_inputs = Flex::row()
                .with_spacing(MODEL_ROW_SPACING)
                .with_child(name_input)
                .with_child(alias_input)
                .finish();

            let mut row = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(REMOVE_MODEL_BUTTON_SPACING)
                .with_child(model_inputs);
            if has_remove_model_button {
                row.add_child(
                    ConstrainedBox::new(remove_button)
                        .with_width(REMOVE_MODEL_BUTTON_COL_WIDTH)
                        .finish(),
                );
            }
            let row = row.finish();

            column.add_child(
                SavePosition::new(
                    Container::new(row).with_margin_bottom(12.).finish(),
                    &model_row_scroll_position_id(i),
                )
                .finish(),
            );
        }

        let add_model_button = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                self.add_model_button_mouse_state.clone(),
            )
            .with_text_label("+ 手动添加".to_string())
            .with_style(UiComponentStyles {
                font_size: Some(14.),
                padding: Some(Coords::uniform(6.).left(8.).right(8.)),
                ..Default::default()
            })
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::AddModel);
            })
            .finish();

        let mut fetch_models_btn_builder = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                self.fetch_models_button_mouse_state.clone(),
            )
            .with_text_label(if self.is_fetching_models {
                "获取中...".to_string()
            } else {
                "获取模型".to_string()
            })
            .with_style(UiComponentStyles {
                font_size: Some(14.),
                padding: Some(Coords::uniform(6.).left(10.).right(10.)),
                ..Default::default()
            });
        if self.is_fetching_models {
            fetch_models_btn_builder = fetch_models_btn_builder.disabled();
        }
        let fetch_models_button = fetch_models_btn_builder
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CustomEndpointModalAction::FetchModels);
            })
            .finish();

        let model_actions_row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(add_model_button)
            .with_child(fetch_models_button)
            .finish();

        let has_status = self.fetch_models_status.is_some();
        column.add_child(
            Container::new(model_actions_row)
                .with_margin_bottom(if has_status { 8. } else { 24. })
                .finish(),
        );

        if let Some((is_err, ref msg)) = self.fetch_models_status {
            let status_color = if is_err {
                theme.ui_error_color().into()
            } else {
                theme.nonactive_ui_text_color().into()
            };
            column.add_child(
                ConstrainedBox::new(
                    Container::new(
                        Text::new(msg.clone(), label_font_family, LABEL_FONT_SIZE)
                            .with_color(status_color)
                            .finish(),
                    )
                    .with_margin_bottom(16.)
                    .finish(),
                )
                .with_max_width(INPUT_WIDTH)
                .finish(),
            );
        }

        // Bottom buttons row
        let mut buttons_row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center);

        // Remove button (only when editing)
        if is_editing {
            buttons_row.add_child(ChildView::new(&self.remove_endpoint_button).finish());
        }

        buttons_row.add_child(Expanded::new(1., Empty::new().finish()).finish());

        buttons_row.add_child(
            appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.cancel_button_mouse_state.clone(),
                )
                .with_text_label("取消".to_string())
                .with_style(button_style)
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(CustomEndpointModalAction::Cancel);
                })
                .finish(),
        );

        let mut save_button = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, self.save_button_mouse_state.clone())
            .with_text_label(if is_editing {
                "保存供应商".to_string()
            } else {
                "添加供应商".to_string()
            })
            .with_style(button_style);
        if !is_valid {
            save_button = save_button.disabled();
        }

        buttons_row.add_child(
            Container::new(
                save_button
                    .build()
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(CustomEndpointModalAction::Save);
                    })
                    .finish(),
            )
            .with_margin_left(12.)
            .finish(),
        );

        let scrollable_content = ClippedScrollable::vertical(
            self.scroll_state.clone(),
            Container::new(column.finish())
                .with_margin_right(SCROLL_CONTENT_RIGHT_MARGIN)
                .finish(),
            ScrollbarWidth::Custom(MODAL_SCROLLBAR_WIDTH),
            theme.nonactive_ui_text_color().into(),
            theme.active_ui_text_color().into(),
            warpui::elements::Fill::None,
        )
        .with_overlayed_scrollbar()
        .with_padding_start(0.)
        .with_padding_end(0.)
        .finish();
        let buttons_row = SavePosition::new(
            Container::new(buttons_row.finish())
                .with_margin_top(8.)
                .with_padding_top(12.)
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .with_margin_right(SCROLL_CONTENT_RIGHT_MARGIN)
                .finish(),
            ACTIONS_POSITION_ID,
        )
        .for_single_frame()
        .finish();

        // Render the schema dropdown popup at the outermost Stack level so it
        // paints after all form content and appears on top of sibling fields.
        let schema_popup = self.schema_dropdown.as_ref(app).render_menu_as_overlay();
        let mut outer_stack = Stack::new();
        outer_stack.add_child(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(
                    Shrinkable::new(1., Clipped::new(scrollable_content).finish()).finish(),
                )
                .with_child(buttons_row)
                .finish(),
        );
        if let Some((popup, positioning)) = schema_popup {
            outer_stack.add_positioned_overlay_child(popup, positioning);
        }
        outer_stack.finish()
    }
}

fn validate_url(url: &str) -> Result<(), &'static str> {
    if url.trim().is_empty() {
        return Ok(());
    }
    validate_custom_endpoint_url(url)
}

fn is_endpoint_form_valid(name: &str, url: &str, api_key: &str, has_models: bool) -> bool {
    !name.trim().is_empty()
        && !url.trim().is_empty()
        && !api_key.trim().is_empty()
        && has_models
        && validate_url(url).is_ok()
}

impl TypedActionView for CustomEndpointModal {
    type Action = CustomEndpointModalAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            CustomEndpointModalAction::Cancel => self.cancel(ctx),
            CustomEndpointModalAction::Save => self.save(ctx),
            CustomEndpointModalAction::AddModel => self.add_model(ctx),
            CustomEndpointModalAction::FetchModels => self.fetch_models(ctx),
            CustomEndpointModalAction::ToggleFetchedModel(idx) => {
                self.toggle_fetched_model(*idx, ctx)
            }
            CustomEndpointModalAction::SelectAllFetchedModels => {
                self.select_all_filtered_fetched_models(ctx)
            }
            CustomEndpointModalAction::ClearFetchedModels => {
                self.clear_fetched_models_selection(ctx)
            }
            CustomEndpointModalAction::ConfirmFetchedModels => self.confirm_fetched_models(ctx),
            CustomEndpointModalAction::CloseFetchedModelPicker => {
                self.fetched_model_picker = None;
                ctx.notify();
            }
            CustomEndpointModalAction::RemoveModel(index) => self.remove_model(*index, ctx),
            CustomEndpointModalAction::RemoveEndpoint => {
                if let Some(index) = self.editing_index {
                    ctx.emit(CustomEndpointModalEvent::RemoveEndpoint { index });
                }
            }
            CustomEndpointModalAction::SetSchema(schema) => {
                self.schema = *schema;
                ctx.notify();
            }
        }
    }
}

#[cfg(test)]
#[path = "custom_inference_modal_tests.rs"]
mod tests;

pub struct CustomEndpointModalViewState {
    state: ModalViewState<Modal<CustomEndpointModal>>,
}

impl CustomEndpointModalViewState {
    pub fn new(state: ModalViewState<Modal<CustomEndpointModal>>) -> Self {
        Self { state }
    }

    pub fn is_open(&self) -> bool {
        self.state.is_open()
    }

    pub fn render(&self) -> Box<dyn Element> {
        self.state.render()
    }

    pub fn set_title<T: View>(&mut self, title: Option<String>, ctx: &mut ViewContext<T>) {
        self.state.view.update(ctx, |modal, ctx| {
            modal.set_title(title);
            ctx.notify();
        });
    }

    pub fn prefill<T: View>(
        &mut self,
        endpoint: Option<&CustomEndpoint>,
        editing_index: Option<usize>,
        ctx: &mut ViewContext<T>,
    ) {
        self.state.view.update(ctx, |modal, ctx| {
            modal.body().update(ctx, |body, ctx| {
                body.prefill(endpoint, editing_index, ctx);
            });
        });
    }

    pub fn open<T: View>(&mut self, ctx: &mut ViewContext<T>) {
        self.state.open();
        self.state.view.update(ctx, |modal, ctx| {
            modal.body().update(ctx, |body, ctx| {
                body.on_open(ctx);
            });
        });
    }

    pub fn close<T: View>(&mut self, ctx: &mut ViewContext<T>) {
        self.state.close();
        self.state.view.update(ctx, |modal, ctx| {
            modal.body().update(ctx, |body, ctx| {
                body.on_close(ctx);
            });
        });
    }
}
