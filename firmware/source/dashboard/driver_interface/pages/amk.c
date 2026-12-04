/**
 * @file amk.c
 * @brief AMK page implementation
 *
 * @author Amruth Nadimpally (nadimpaa@purdue.edu)
 * @author Aditya Saini (sain91@purdue.edu)
 */

#include "amk.h"

#include "can_library/generated/DASHBOARD.h"
#include "nextion/nextion.h"
#include "colors.h"

typedef struct {
    char *state;
    char *error;
    char *diagnostic;
    char *on;
} AMK_objects_t;

static void update_diagnostic_display(
    AMK_objects_t objects,
    uint32_t diagnostic_number,
    AMK_state_t inverter_state,
    bool has_error,
    bool inverter_on,
    bool any_stale,
    bool is_stale
) {
    if (is_stale) {
        NXT_setFontColor(objects.state, WHITE);
        NXT_setText(objects.state, "MAIN STALE");
        NXT_setText(objects.error, "--");
        NXT_setText(objects.diagnostic, "--");
        NXT_setText(objects.on, "--");
        return;
    }

    if (any_stale) {
        NXT_setFontColor(objects.state, RED);
        NXT_setText(objects.state, "AMK STALE");
        NXT_setText(objects.error, "--");
        NXT_setText(objects.diagnostic, "--");
        NXT_setText(objects.on, "--");
        return;
    }

    switch(inverter_state) {
        case AMK_STATE_OFF:
            NXT_setText(objects.state, "OFF");
            break;
        case AMK_STATE_STARTING:
            NXT_setText(objects.state, "STARTING");
            break;
        case AMK_STATE_RUNNING:
            NXT_setText(objects.state, "RUNNING");
            break;
        case AMK_STATE_RECOVERING:
            NXT_setText(objects.state, "RECOVERING");
            break;
        case AMK_STATE_FATAL:
            NXT_setText(objects.state, "FATAL");
            break;
        default:
            NXT_setText(objects.state, "UNKNOWN");
            break;
    }

    if (has_error) {
        NXT_setFontColor(objects.error, RED);
        NXT_setText(objects.error, "ERROR");
        NXT_setTextFormatted(objects.diagnostic, "%d", diagnostic_number);
    } else {
        NXT_setFontColor(objects.error, GREEN);
        NXT_setText(objects.error, "OK");
        NXT_setText(objects.diagnostic, "NONE");
    }
    
    if (inverter_on) {
        NXT_setFontColor(objects.on, GREEN);
        NXT_setText(objects.on, "ON");
    } else {
        NXT_setFontColor(objects.on, RED);
        NXT_setText(objects.on, "OFF");
    }
}

void amk_telemetry_update() {
    bool main_stale = can_data.amk_states.is_stale();

    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVA_STATE,
            .error = INVA_ERROR,
            .diagnostic = INVA_DIAGNOSTIC,
            .on = INVA_ON
        },
        can_data.INVA_ERR_1.AMK_DiagnosticNumber,
        can_data.amk_states.inva_state,
        can_data.INVA_INFO.AMK_Status_bError,
        can_data.INVA_INFO.AMK_Status_bInverterOn,
        can_data.INVA_CRIT.is_stale() || can_data.INVA_INFO.is_stale() || can_data.INVA_ERR_1.is_stale() || can_data.INVA_TEMPS.is_stale(),
        main_stale
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVB_STATE,
            .error = INVB_ERROR,
            .diagnostic = INVB_DIAGNOSTIC,
            .on = INVB_ON
        },
        can_data.INVB_ERR_1.AMK_DiagnosticNumber,
        can_data.amk_states.invb_state,
        can_data.INVB_INFO.AMK_Status_bError,
        can_data.INVB_INFO.AMK_Status_bInverterOn,
        can_data.INVB_CRIT.is_stale() || can_data.INVB_INFO.is_stale() || can_data.INVB_ERR_1.is_stale() || can_data.INVB_TEMPS.is_stale(),
        main_stale
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVC_STATE,
            .error = INVC_ERROR,
            .diagnostic = INVC_DIAGNOSTIC,
            .on = INVC_ON
        },
        can_data.INVC_ERR_1.AMK_DiagnosticNumber,
        can_data.amk_states.invc_state,
        can_data.INVC_INFO.AMK_Status_bError,
        can_data.INVC_INFO.AMK_Status_bInverterOn,
        can_data.INVC_CRIT.is_stale() || can_data.INVC_INFO.is_stale() || can_data.INVC_ERR_1.is_stale() || can_data.INVC_TEMPS.is_stale(),
        main_stale
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVD_STATE,
            .error = INVD_ERROR,
            .diagnostic = INVD_DIAGNOSTIC,
            .on = INVD_ON
        },
        can_data.INVD_ERR_1.AMK_DiagnosticNumber,
        can_data.amk_states.invd_state,
        can_data.INVD_INFO.AMK_Status_bError,
        can_data.INVD_INFO.AMK_Status_bInverterOn,
        can_data.INVD_CRIT.is_stale() || can_data.INVD_INFO.is_stale() || can_data.INVD_ERR_1.is_stale() || can_data.INVD_TEMPS.is_stale(),
        main_stale
    );
}