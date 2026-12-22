# Repeatable fixture suite. No credentials, user input or desktop control required.
$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot '..\rust\Cargo.toml'
$groups = [ordered]@{
    '01-work-edge' = @('cdp::unbound_actions_do_not_retarget_an_unrelated_tab', 'cdp::tests::doctor_recognizes_only_a_local_edge_browser_endpoint', 'cdp::tests::framed_cdp_response_ends_before_keepalive_and_rejects_short_data')
    '02-settings' = @('brain::tests::probes_match_chat_for_every_curated_model_and_level','brain::tests::legacy_provider_settings_and_errors_are_handled_locally','brain::tests::probe_never_borrows_another_endpoint_credential', 'console::tests::console_server_serves_auth_state_and_rejects_unauth', 'state::tests::prefs_patch_preserves_unknown_keys_and_clamps')
    '03-wechat-feishu' = @('uia_html::tests::uia_hard_excludes_wechat_and_feishu', 'safety::tests::action_gate_enforces_wechat_modes_and_redlines')
    '04-permission' = @('mcp::tests::mcp_gates_have_receipts_before_any_input_or_cdp_connection', 'safety::tests::desktop_writer_lock_blocks_contender', 'uia_html::tests::password_is_geometry_only_even_with_a_provider_supplied_name')
    '05-live-interruption' = @('voice::tests::silence_tap_cancel_and_normal_speech_are_distinct', 'voice::tests::friendly_voice_errors_hide_raw_responses', 'brain::tests::loopback_sse_reports_progress_before_final_chunk','sse::tests::split_utf8_and_tool_arguments_only_dispatch_at_done','sse::tests::truncated_or_bad_tool_stream_is_never_actionable','brain::tests::live_steering_injects_user_hint_and_skips_stale_tool_calls','hud::tests::stale_voice_cannot_submit_or_cancel_a_new_turn')
    '06-replay' = @('brain::tests::local_recipe_command_bypasses_model_and_history','recipe::tests::legacy_template_stays_on_origin_and_cannot_escape_the_store','recipe::tests::stop_between_recipe_steps_keeps_count_without_replay')
    '07-sheet-copy' = @('win32_desktop::document_and_clipboard_changes_invalidate_a_paste', 'win32_desktop::malformed_cell_does_not_shift_resume_indices','win32_desktop::tests::stale_or_racing_copy_never_returns_old_text','win32_desktop::tests::dense_and_sparse_readback_avoid_neighbour_disclosure')
    '08-batch-resume' = @('checkpoint::tests::two_pauses_consume_only_the_remaining_suffix','checkpoint::tests::nested_interrupts_never_replay_an_uncertain_step')
    '09-hud-dpi' = @('hud::one_hud_per_state_directory_with_clean_reopen', 'hud::hud_negative_monitor_coordinates_and_dpi_changes', 'hud::tests::native_edit_is_the_only_background_in_its_exact_rect','hud::tests::send_btn_circle_is_concentric_and_render_pill_smooth')
    '10-visual-feedback' = @('brain::tests::agent_turn_handles_tool_error_honestly_and_cancel', 'ocr::synthetic_crop_has_bounded_local_result','frames::tests::unchanged_crop_and_window_switch','win32_desktop::tests::roi_diff_detects_local_mark_and_ignores_banner','receipt::tests::evidence_is_specific_to_the_action')
    '11-hotkey-safety' = @('panic_log_does_not_copy_payload','win32_desktop::detached_hud_survives_private_console_interrupt','input_guard::tests::every_prefix_releases_only_owned_keys','input_guard::tests::two_failed_releases_stop_without_replay','input_guard::tests::closing_blocks_new_input_and_drains_current_release','brain::text_model_requires_explicit_hotkey_target','win32_desktop::hotkey_host_and_malformed_keys_fail_closed','safety::tests::hotkey_blocks_dangerous_combos')
    '12-human-handoff' = @('hitl::batch_and_single_writes_share_protection','hitl::capture_must_finish_before_resume','hitl::tests::channel_isolation_and_yield','hitl::tests::stop_never_restarts','hitl::tests::two_manual_cells_survive_two_resumes','hitl::tests::private_popup_and_submit_do_not_replay','hitl::tests::wake_is_opt_in_and_motion_disarms_it','uia_html::tsv_fingerprints_use_real_coordinates')
    '13-guidance' = @('state::point_shortcuts_are_opt_out_and_survive_mode_updates','mcp::tests::cursor_and_guidance_contract_is_additive_and_fail_closed','guidance::tests::edges_and_mixed_dpi','guidance::tests::exact_target_and_safe_label','guidance::tests::smallest_visible_control','guidance::native::tests::inert_hidden_overlay_never_takes_focus','guidance::native::tests::overlapping_secrets_block_even_at_the_edge','brain::delegate::point_question_never_runs_tools_or_retries','mcp::tests::tutor_cannot_be_promoted_or_focus_windows','settings_panel::tests::sleek_menu_layout_fits_compactly_with_no_overlap')
    '14-live-voice' = @('speech::session::tests::prewarm_is_exclusive_and_rejection_does_not_retry','speech::session::tests::isolate_and_expire','speech::session::tests::require_closed_turn_and_reject_old_items','speech::tests::hold_and_manual_release_never_commit_silence','speech::tests::turn_boundaries_and_interim_text','speech::tests::route_respects_origin_and_manual_disable','speech::tests::speech_controls_are_not_substrings','speech::tests::interruptions_are_latched_and_never_replayed','voice::tests::silence_tap_cancel_and_normal_speech_are_distinct','hud::tests::stale_voice_cannot_submit_or_cancel_a_new_turn')
    '15-guided-path' = @('guidance::native::walk::tests::mouse_countdown_cancels_or_dispatches_once','guidance::native::buttons::tests::local_click_requires_same_button_real_source_and_fresh_release','guidance::route::tests::nested_path_requires_stable_visible_successor','guidance::route::tests::reject_ambiguous_sensitive_or_unbound','guidance::route::tests::only_inside_press_release_counts','guidance::route::tests::exact_local_intent_does_not_mean_click','guidance::native::walk::tests::handoff_is_one_step_only','guidance::native::walk::tests::three_frames_on_private_desktop','mcp::tests::guide_contract_never_degrades_to_a_click')
    '16-window-fallback' = @('brain::readback::tests::timeout_needs_a_later_same_window_image_in_the_answer_request','brain::readback::tests::policy_and_write_failures_are_never_downgraded','brain::tests::agent_turn_handles_tool_error_honestly_and_cancel')
    '17-window-navigation' = @('win32_desktop::navigation::shell_transition_needs_two_known_owners','win32_desktop::navigation::taskbar::tests::signed_edges_and_mixed_dpi','win32_desktop::navigation::taskbar::tests::reveal_requires_stable_visible_registered_bar','win32_desktop::navigation::restoration_yields_to_input','win32_desktop::navigation::taskbar::tests::exact_preview_and_no_ambiguity','win32_desktop::navigation::taskbar::tests::transient_focus_does_not_confirm_or_authorize_another_click','win32_desktop::navigation::taskbar::tests::group_buttons_are_menu_items_and_close_is_never_a_preview','win32_desktop::navigation::taskbar::tests::icon_has_to_match_multiple_colors','win32_desktop::frame::rejects_recycled_minimized_and_resized','win32_desktop::frame::only_technical_gaps_can_use_images','uia_html::cooldown_is_window_and_process_local')
    '18-office' = @('win32_desktop::cursor::logo_cursor_is_transparent_rounded_and_dpi_scaled','win32_desktop::cursor::click_feedback_has_eight_logo_dots_and_a_clear_center','win32_desktop::cursor::pointer_stops_before_next_frame_on_takeover','hitl::office_resume_preserves_manual_cells_and_page','traversal::tests::overlap_reorder_and_additions','traversal::tests::bounded_incomplete_and_ambiguous','receipt::exclusive_counts_and_uncertain_inputs','hitl::status_is_local_and_stop_forgets_counts','speech::control_and_late_frames')
}
$build = & cargo test --manifest-path $manifest --offline --no-run --message-format=json
if ($LASTEXITCODE -ne 0) { throw 'Offline test compilation failed.' }
$testExe = $build | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'bob-pilot' -and $_.profile.test -and $_.executable } |
    Select-Object -Last 1 -ExpandProperty executable
if (-not $testExe) { throw 'No BobPilot test executable found.' }
$results = foreach ($entry in $groups.GetEnumerator()) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $names = $entry.Value
    $log = & $testExe --exact --test-threads=1 @names
    $code = $LASTEXITCODE
    $passed = @($log | Where-Object { $_ -match '^test .+ \.\.\. ok$' }).Count
    [pscustomobject]@{
        scenario = $entry.Key
        ok = ($code -eq 0 -and $passed -eq $names.Count)
        passed = $passed
        expected = $names.Count
        elapsed_ms = $timer.ElapsedMilliseconds
    }
}
$failures = @($results | Where-Object { -not $_.ok })
[pscustomobject]@{ mode = 'offline-fixtures'; passed_groups = $groups.Count - $failures.Count; total_groups = $groups.Count; cases = $results; paid_api_calls = 0 } | ConvertTo-Json -Depth 4
if ($failures.Count -gt 0) { exit 1 }
