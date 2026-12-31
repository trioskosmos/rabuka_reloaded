/* vm_internal.h — cross-TU decoder surface for the bytecode VM (R3). */
#ifndef RB_VM_INTERNAL_H
#define RB_VM_INTERNAL_H
#include "rabuka_internal.h"

typedef struct { const unsigned char *p; const unsigned char *end; int ability; } Rdr;

char *rb_vm_strdup(const char *s);
int rb_vm_rd_u8(Rdr *r, uint8_t *out);
int rb_vm_rd_len(Rdr *r, uint32_t *out);
int rb_vm_rd_idx(Rdr *r, uint32_t *out);
int rb_vm_rd_int(Rdr *r, int64_t *out);
int rb_vm_skip_value(Rdr *r, uint8_t tag);
Condition *rb_vm_read_condition(Rdr *r);
Condition *rb_vm_read_condition_fields(Rdr *r, uint8_t variant);
AbilityEffect *rb_vm_decode_effect_body(Rdr *r);
Condition *rb_decode_condition_direct(Rdr *r, uint8_t variant);
void rb_note_decode_fallback(int ability, const char *field, const char *value);

#endif /* RB_VM_INTERNAL_H */
