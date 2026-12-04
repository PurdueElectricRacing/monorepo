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
    AMK_state_t inverter_state,
    bool main_stale,
    bool has_error,
    bool inverter_on,
    bool info_stale,
    uint32_t diagnostic_number,
    bool err_stale
) {
    NXT_setFontColor(objects.state, WHITE);
    if (main_stale) {
        NXT_setText(objects.state, "MAIN STALE");
    } else {
        switch (inverter_state) {
            case AMK_STATE_OFF:        NXT_setText(objects.state, "OFF");        break;
            case AMK_STATE_STARTING:   NXT_setText(objects.state, "STARTING");   break;
            case AMK_STATE_RUNNING:    NXT_setText(objects.state, "RUNNING");    break;
            case AMK_STATE_RECOVERING: NXT_setText(objects.state, "RECOVERING"); break;
            case AMK_STATE_FATAL:      NXT_setText(objects.state, "FATAL");      break;
            default:                   NXT_setText(objects.state, "UNKNOWN");    break;
        }
    }

    if (info_stale) {
        NXT_setFontColor(objects.error, RED);
        NXT_setText(objects.error, "STALE");
        NXT_setFontColor(objects.on, WHITE);
        NXT_setText(objects.on, "--");
        NXT_setText(objects.diagnostic, "--");
        return;
    }

    if (has_error) {
        NXT_setFontColor(objects.error, RED);
        NXT_setText(objects.error, "ERROR");
        if (err_stale) {
            NXT_setText(objects.diagnostic, "--");
        } else {
            NXT_setTextFormatted(objects.diagnostic, "%d", diagnostic_number);
        }
    } else {
        NXT_setFontColor(objects.error, GREEN);
        NXT_setText(objects.error, "OK");
        NXT_setText(objects.diagnostic, "NONE");
    }

    NXT_setFontColor(objects.on, inverter_on ? GREEN : RED);
    NXT_setText(objects.on, inverter_on ? "ON" : "OFF");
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
        can_data.amk_states.inva_state,
        main_stale,
        can_data.INVA_INFO.AMK_Status_bError,
        can_data.INVA_INFO.AMK_Status_bInverterOn,
        can_data.INVA_INFO.is_stale(),
        can_data.INVA_ERR_1.AMK_DiagnosticNumber,
        can_data.INVA_ERR_1.is_stale()
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVB_STATE,
            .error = INVB_ERROR,
            .diagnostic = INVB_DIAGNOSTIC,
            .on = INVB_ON
        },
        can_data.amk_states.invb_state,
        main_stale,
        can_data.INVB_INFO.AMK_Status_bError,
        can_data.INVB_INFO.AMK_Status_bInverterOn,
        can_data.INVB_INFO.is_stale(),
        can_data.INVB_ERR_1.AMK_DiagnosticNumber,
        can_data.INVB_ERR_1.is_stale()
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVC_STATE,
            .error = INVC_ERROR,
            .diagnostic = INVC_DIAGNOSTIC,
            .on = INVC_ON
        },
        can_data.amk_states.invc_state,
        main_stale,
        can_data.INVC_INFO.AMK_Status_bError,
        can_data.INVC_INFO.AMK_Status_bInverterOn,
        can_data.INVC_INFO.is_stale(),
        can_data.INVC_ERR_1.AMK_DiagnosticNumber,
        can_data.INVC_ERR_1.is_stale()
    );
    update_diagnostic_display(
        (AMK_objects_t){
            .state = INVD_STATE,
            .error = INVD_ERROR,
            .diagnostic = INVD_DIAGNOSTIC,
            .on = INVD_ON
        },
        can_data.amk_states.invd_state,
        main_stale,
        can_data.INVD_INFO.AMK_Status_bError,
        can_data.INVD_INFO.AMK_Status_bInverterOn,
        can_data.INVD_INFO.is_stale(),
        can_data.INVD_ERR_1.AMK_DiagnosticNumber,
        can_data.INVD_ERR_1.is_stale()
    );
}
