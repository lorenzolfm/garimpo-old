use diesel::expression_methods::ExpressionMethods as _;

let _ = database::schema::admin_user_totps::last_step.eq(0_i64);
