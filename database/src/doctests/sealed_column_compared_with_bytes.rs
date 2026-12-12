use diesel::expression_methods::ExpressionMethods as _;

let _ = database::schema::admin_users::email.eq(vec![0_u8; 31]);
