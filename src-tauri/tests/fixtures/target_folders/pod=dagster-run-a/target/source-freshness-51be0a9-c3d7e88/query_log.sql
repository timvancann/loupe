-- created_at: 2026-12-13T11:08:07.947405+00:00
-- finished_at: 2026-12-13T11:08:07.947877+00:00
-- elapsed: 472us
-- outcome: success
-- dialect: duckdb
-- node_id: not available
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "connection_name": "", "dbt_version": "2.0.0", "profile_name": "loupe_fixture", "target_name": "dev"} */


create table if not exists main.raw_payments as select * from (values (1, 1, 10, now() - interval 3 hour), (2, 2, 25, now() - interval 2 hour), (3, 3, 5, now() - interval 30 hour)) t(id, order_id, amount, loaded_at)
;
-- created_at: 2026-12-13T11:08:07.950353+00:00
-- finished_at: 2026-12-13T11:08:07.950609+00:00
-- elapsed: 256us
-- outcome: success
-- dialect: duckdb
-- node_id: source.loupe_fixture.raw.raw_payments
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "source.loupe_fixture.raw.raw_payments", "profile_name": "loupe_fixture", "target_name": "dev"} */
select
      max(loaded_at) as max_loaded_at,
      now() as snapshotted_at
    from "fixture"."main"."raw_payments"
    
  ;
