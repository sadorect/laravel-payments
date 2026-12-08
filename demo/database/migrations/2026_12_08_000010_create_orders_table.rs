use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("orders", |table| {
            table.id();
            table.string("reference").unique();
            table.string("email");
            table.big_integer("amount");
            table.string("currency");
            table.string("gateway");
            table.string("status");
            table.string("payment_id").nullable();
            table.timestamps();
        })
        .await
}
