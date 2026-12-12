//! The generated adapter creates a local owned Thorn string from each
//! message. Only a copy of the result bytes comes back to the owner.
use super::*;

impl<'a> Gen<'a> {
    pub(super) fn task_call(
        &mut self,
        fx: &mut Fx<'a>,
        op: TaskOp,
        args: &[TExpr],
        a: &[String],
        ty: Ty,
    ) -> Val {
        self.tasks = true;
        let id = match op {
            TaskOp::Map(id) | TaskOp::Serve(id) => id,
            _ => {
                let call = match op {
                    TaskOp::Cancelled => "th_task_cancelled()".into(),
                    TaskOp::Cancel => "th_task_cancel()".into(),
                    TaskOp::Drain => "th_task_drain()".into(),
                    TaskOp::Worker => "th_task_worker()".into(),
                    TaskOp::Wait => format!("th_task_wait({})", a[0]),
                    _ => unreachable!(),
                };
                return self.new_owned(fx, ty, &call);
            }
        };
        let job = self.task_adapter(id, args[4].ty);
        let result = fx.tmp(self.cty(ty), ty, true);
        let env = self.cty(args[4].ty);
        let context = &a[4];
        let params = format!("{}, {}, {}, {job}, &context", a[1], a[2], a[3]);
        fx.line("rt_flush();");
        fx.line(&format!("{{ {env} context = {context};"));
        let first = &a[0];
        if matches!(op, TaskOp::Serve(_)) {
            fx.line(&format!(
                "ThornResult reply = th_task_serve({first}, {params});"
            ));
            fx.line(&format!(
                "Str text = th_copy_result(&reply);
                {result}.ok = reply.ok;
                if (reply.ok) {result}.u.v = text; else {result}.u.e = text;"
            ));
        } else {
            let key = self.key(args[0].ty);
            fx.line(&format!(
                "int64_t n = len_{key}({first});
                ThornView *inbox = n ? rt_calloc((size_t)n, sizeof *inbox) : NULL;
                ThornResult *outbox = n ? rt_calloc((size_t)n, sizeof *outbox) : NULL;
                for (int64_t j = 0; j < n; ++j) {{
                    Str item = ({first})->data[j];
                    inbox[j] = (ThornView){{str_ptr(item), (size_t)str_bytes(item)}};
                }}
                ThornResult reply = th_task_map(inbox, n, {params}, outbox);
                {result}.ok = reply.ok;
                if (!reply.ok) {{
                    {result}.u.e = th_copy_result(&reply);
                }} else {{
                    {result}.u.v = n ? alloc_{key}(n) : NULL;
                    for (int64_t j = 0; j < n; ++j) {{
                        {result}.u.v->data[j] = th_copy_result(&outbox[j]);
                        {result}.u.v->len++;
                    }}
                }}
                rt_free(outbox);
                rt_free(inbox);"
            ));
        }
        fx.line("}");
        Val {
            c: result,
            owned: true,
        }
    }

    fn task_adapter(&mut self, id: FnId, env: Ty) -> String {
        let tag = format!("worker_{}_{}", id, self.fnvals.len());
        let f = &self.fns[id as usize];
        let ctx = if f.env.is_some() {
            let c = self.cty(env);
            format!("{c} local = *(const {c} *)context;")
        } else {
            "(void)context;".into()
        };
        let call = self.call_code(id, &Val::b("local"), &["message".into()]);
        let release = if self.consumed[id as usize][0] {
            ""
        } else {
            "release_str(message);"
        };
        let get = if matches!(self.kind(f.ret), TyKind::Result(..)) {
            "bool ok = result.ok; Str text = ok ? result.u.v : result.u.e;"
        } else {
            "bool ok = true; Str text = result;"
        };
        let ret = self.cty(f.ret);
        writeln!(self.fnvals, "static ThornResult {tag}(const void *context, ThornView input) {{
            {ctx}
            if (!th_valid_utf8((const unsigned char *)input.data, input.len))
                return th_task_invalid_text();
            Str message = str_new(input.data, (int64_t)input.len);
            {ret} result = {call};
            {release}
            {get}
            ThornResult copy = th_task_copy(ok, (ThornView){{str_ptr(text), (size_t)str_bytes(text)}});
            release_str(text);
#ifdef THORN_DEBUG_ALLOC
            if (rt_live != rt_forever) rt_debug_fail(\"worker allocation leaked\");
#endif
            return copy;
        }}").unwrap();
        tag
    }
}
