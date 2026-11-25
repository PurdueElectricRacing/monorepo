
#include "rtos/rtos.h"

typedef enum {
    UNKNOWN  = 0,
    HEALTHY  = 1,
    DEGRADED = 2,
    FAILED   = 3,
} node_state_t;

// todo generate this
typedef enum {
    DASH = 0,
    ABOX = 1,
    MAIN = 2,
    NUM_NODES
} node_id_t;

static constexpr node_id_t SELF_NODE_ID = DASH;

node_state_t node_states[NUM_NODES] = {
    UNKNOWN, UNKNOWN, UNKNOWN
};


static constexpr TickType_t TOLERANCE_MS = 10;

void sync_CALLBACK() {
    
}

void evaluate_peer() {

}


void peer_eval_periodic() {

    for (int i = 0; i < NUM_NODES; i++) {
        if (i == SELF_NODE_ID) {
            continue;
        }

    }

    // todo evaluate self

}