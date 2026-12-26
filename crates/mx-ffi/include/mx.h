#ifndef MX_H
#define MX_H
#include <stdint.h>
typedef struct MxSession MxSession;
MxSession *mx_open(const char *json);
MxSession *mx_load(const char *dir);
int32_t mx_save_as(MxSession *s, const char *dir);
int32_t mx_save(MxSession *s);
int32_t mx_apply(MxSession *s, const char *command_json);
int32_t mx_undo(MxSession *s);
int32_t mx_redo(MxSession *s);
char *mx_export(MxSession *s);
const char *mx_last_error(void);
void mx_string_free(char *p);
void mx_close(MxSession *s);
#endif
