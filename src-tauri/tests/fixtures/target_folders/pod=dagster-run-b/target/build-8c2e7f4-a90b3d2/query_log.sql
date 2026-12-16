-- created_at: 2026-12-13T11:08:02.240071+00:00
-- finished_at: 2026-12-13T11:08:02.240446+00:00
-- elapsed: 375us
-- outcome: success
-- dialect: duckdb
-- node_id: not available
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "connection_name": "", "dbt_version": "2.0.0", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select schema_name
    from system.information_schema.schemata
    
    where lower(catalog_name) = '"fixture"'
    
  
  ;
-- created_at: 2026-12-13T11:08:02.240622+00:00
-- finished_at: 2026-12-13T11:08:02.240784+00:00
-- elapsed: 162us
-- outcome: success
-- dialect: duckdb
-- node_id: not available
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "connection_name": "", "dbt_version": "2.0.0", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
        select type from duckdb_databases()
        where lower(database_name)='fixture'
        and type='sqlite'
    
  ;
-- created_at: 2026-12-13T11:08:02.240858+00:00
-- finished_at: 2026-12-13T11:08:02.240940+00:00
-- elapsed: 82us
-- outcome: success
-- dialect: duckdb
-- node_id: not available
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "connection_name": "", "dbt_version": "2.0.0", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    
        create schema if not exists "fixture"."main"
    ;
-- created_at: 2026-12-13T11:08:02.241373+00:00
-- finished_at: 2026-12-13T11:08:02.241699+00:00
-- elapsed: 326us
-- outcome: success
-- dialect: duckdb
-- node_id: operation.loupe_fixture.loupe_fixture-on-run-start-0
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "connection_name": "", "dbt_version": "2.0.0", "profile_name": "loupe_fixture", "target_name": "dev"} */


create table if not exists main.raw_payments as select * from (values (1, 1, 10, now() - interval 3 hour), (2, 2, 25, now() - interval 2 hour), (3, 3, 5, now() - interval 30 hour)) t(id, order_id, amount, loaded_at)
;
-- created_at: 2026-12-13T11:08:02.242857+00:00
-- finished_at: 2026-12-13T11:08:02.244680+00:00
-- elapsed: 1ms
-- outcome: success
-- dialect: duckdb
-- node_id: seed.loupe_fixture.raw_orders
-- query_id: not available
-- desc: get_relation > list_relations call
SELECT table_catalog, table_schema, table_name, table_type FROM information_schema.tables WHERE table_schema = 'main' AND lower(table_catalog) = lower('fixture');
-- created_at: 2026-12-13T11:08:02.245469+00:00
-- finished_at: 2026-12-13T11:08:02.245999+00:00
-- elapsed: 530us
-- outcome: success
-- dialect: duckdb
-- node_id: seed.loupe_fixture.raw_orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "seed.loupe_fixture.raw_orders", "profile_name": "loupe_fixture", "target_name": "dev"} */
truncate table "fixture"."main"."raw_orders";
-- created_at: 2026-12-13T11:08:02.246118+00:00
-- finished_at: 2026-12-13T11:08:02.246349+00:00
-- elapsed: 231us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_payments
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_payments", "profile_name": "loupe_fixture", "target_name": "dev"} */

  
  create view "fixture"."main"."stg_payments__dbt_tmp" as (
    select
    id as payment_id,
    order_id,
    amount
from "fixture"."main"."raw_payments"
  );
;
-- created_at: 2026-12-13T11:08:02.246978+00:00
-- finished_at: 2026-12-13T11:08:02.247148+00:00
-- elapsed: 170us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_payments
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_payments", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter view "fixture"."main"."stg_payments" rename to "stg_payments__dbt_backup";
-- created_at: 2026-12-13T11:08:02.247490+00:00
-- finished_at: 2026-12-13T11:08:02.247627+00:00
-- elapsed: 137us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_payments
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_payments", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter view "fixture"."main"."stg_payments__dbt_tmp" rename to "stg_payments";
-- created_at: 2026-12-13T11:08:02.248155+00:00
-- finished_at: 2026-12-13T11:08:02.248313+00:00
-- elapsed: 158us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_payments
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_payments", "profile_name": "loupe_fixture", "target_name": "dev"} */

      drop view if exists "fixture"."main"."stg_payments__dbt_backup" cascade
    ;
-- created_at: 2026-12-13T11:08:02.246831+00:00
-- finished_at: 2026-12-13T11:08:02.248935+00:00
-- elapsed: 2ms
-- outcome: success
-- dialect: duckdb
-- node_id: seed.loupe_fixture.raw_orders
-- query_id: not available
-- desc: add_query adapter call

          COPY "fixture"."main"."raw_orders" FROM '/tmp/loupe-fixtures/w6/proj/seeds/raw_orders.csv' (FORMAT CSV, HEADER TRUE, DELIMITER ',')
        ;
-- created_at: 2026-12-13T11:08:02.251633+00:00
-- finished_at: 2026-12-13T11:08:02.251825+00:00
-- elapsed: 192us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

  
  create view "fixture"."main"."stg_orders__dbt_tmp" as (
    select
    id as order_id,
    customer,
    status
from "fixture"."main"."raw_orders"
  );
;
-- created_at: 2026-12-13T11:08:02.251716+00:00
-- finished_at: 2026-12-13T11:08:02.252223+00:00
-- elapsed: 507us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.unique_stg_payments_payment_id.3744510712
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.unique_stg_payments_payment_id.3744510712", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    

select
    payment_id as unique_field,
    count(*) as n_records

from "fixture"."main"."stg_payments"
where payment_id is not null
group by payment_id
having count(*) > 1



  
  
      
    ) dbt_internal_test;
-- created_at: 2026-12-13T11:08:02.252377+00:00
-- finished_at: 2026-12-13T11:08:02.252545+00:00
-- elapsed: 168us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_orders", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter view "fixture"."main"."stg_orders" rename to "stg_orders__dbt_backup";
-- created_at: 2026-12-13T11:08:02.252932+00:00
-- finished_at: 2026-12-13T11:08:02.253065+00:00
-- elapsed: 133us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_orders", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter view "fixture"."main"."stg_orders__dbt_tmp" rename to "stg_orders";
-- created_at: 2026-12-13T11:08:02.253572+00:00
-- finished_at: 2026-12-13T11:08:02.253688+00:00
-- elapsed: 116us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.stg_orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.stg_orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

      drop view if exists "fixture"."main"."stg_orders__dbt_backup" cascade
    ;
-- created_at: 2026-12-13T11:08:02.255728+00:00
-- finished_at: 2026-12-13T11:08:02.256039+00:00
-- elapsed: 311us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.not_null_stg_orders_order_id.81cfe2fe64
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.not_null_stg_orders_order_id.81cfe2fe64", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    



select order_id
from "fixture"."main"."stg_orders"
where order_id is null



  
  
      
    ) dbt_internal_test;
-- created_at: 2026-12-13T11:08:02.255574+00:00
-- finished_at: 2026-12-13T11:08:02.256057+00:00
-- elapsed: 483us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.unique_stg_orders_order_id.e3b841c71a
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.unique_stg_orders_order_id.e3b841c71a", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    

select
    order_id as unique_field,
    count(*) as n_records

from "fixture"."main"."stg_orders"
where order_id is not null
group by order_id
having count(*) > 1



  
  
      
    ) dbt_internal_test;
-- created_at: 2026-12-13T11:08:02.256989+00:00
-- finished_at: 2026-12-13T11:08:02.257202+00:00
-- elapsed: 213us
-- outcome: success
-- dialect: duckdb
-- node_id: unit_test.loupe_fixture.orders.test_orders_revenue
-- query_id: not available
-- desc: Get table schema
DESCRIBE "fixture"."main"."stg_orders";
-- created_at: 2026-12-13T11:08:02.256957+00:00
-- finished_at: 2026-12-13T11:08:02.257593+00:00
-- elapsed: 636us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.accepted_values_stg_orders_status__placed__shipped.0b09736f95
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.accepted_values_stg_orders_status__placed__shipped.0b09736f95", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    

with all_values as (

    select
        status as value_field,
        count(*) as n_records

    from "fixture"."main"."stg_orders"
    group by status

)

select *
from all_values
where value_field not in (
    'placed','shipped'
)



  
  
      
    ) dbt_internal_test;
-- created_at: 2026-12-13T11:08:02.258481+00:00
-- finished_at: 2026-12-13T11:08:02.258666+00:00
-- elapsed: 185us
-- outcome: success
-- dialect: duckdb
-- node_id: unit_test.loupe_fixture.orders.test_orders_revenue
-- query_id: not available
-- desc: Get table schema
DESCRIBE "fixture"."main"."stg_payments";
-- created_at: 2026-12-13T11:08:02.260543+00:00
-- finished_at: 2026-12-13T11:08:02.260750+00:00
-- elapsed: 207us
-- outcome: success
-- dialect: duckdb
-- node_id: unit_test.loupe_fixture.orders.test_orders_revenue
-- query_id: not available
-- desc: get_column_schema_from_query adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "unit_test.loupe_fixture.orders.test_orders_revenue", "profile_name": "loupe_fixture", "target_name": "dev"} */
select * from (
        select
    o.order_id,
    o.customer,
    o.status,
    coalesce(sum(p.amount), 0) as revenue
from "fixture"."main"."stg_orders" o
left join "fixture"."main"."stg_payments" p on p.order_id = o.order_id
group by 1, 2, 3
    ) as __dbt_sbq
    where false
    limit 0
;
-- created_at: 2026-12-13T11:08:02.258858+00:00
-- finished_at: 2026-12-13T11:08:02.260992+00:00
-- elapsed: 2ms
-- outcome: error
-- error vendor code: -2147483648
-- error message: Internal: Binder Error: Referenced column "nope_column" not found in FROM clause!
Candidate bindings: "order_id"

LINE 10:       select * from "fixture"."main"."stg_orders" where nope_column > 1
                                                                 ^
-- dialect: duckdb
-- node_id: model.loupe_fixture.broken
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.broken", "profile_name": "loupe_fixture", "target_name": "dev"} */

  
    
    
    create  table
      "fixture"."main"."broken__dbt_tmp"
  
    as (
      select * from "fixture"."main"."stg_orders" where nope_column > 1
    );
  
    
  ;
-- created_at: 2026-12-13T11:08:02.261612+00:00
-- finished_at: 2026-12-13T11:08:02.262570+00:00
-- elapsed: 958us
-- outcome: success
-- dialect: duckdb
-- node_id: unit_test.loupe_fixture.orders.test_orders_revenue
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "unit_test.loupe_fixture.orders.test_orders_revenue", "profile_name": "loupe_fixture", "target_name": "dev"} */
-- Build actual result given inputs
WITH
            	fixture_main_stg_orders as (SELECT CAST(1 AS bigint) AS order_id, CAST('a' AS varchar) AS customer, CAST('placed' AS varchar) AS status),
  	fixture_main_stg_payments as (SELECT CAST(1 AS integer) AS payment_id, CAST(1 AS integer) AS order_id, CAST(3 AS integer) AS amount
UNION ALL
SELECT CAST(2 AS integer) AS payment_id, CAST(1 AS integer) AS order_id, CAST(4 AS integer) AS amount),
  	fixture_main_orders_expect as (SELECT CAST(1 AS bigint) AS order_id, CAST(NULL AS varchar) AS customer, CAST(NULL AS varchar) AS status, CAST(7 AS decimal(38, 0)) AS revenue),
  	fixture_main_orders_actual as (select
    o.order_id,
    o.customer,
    o.status,
    coalesce(sum(p.amount), 0) as revenue
from fixture_main_stg_orders o
left join fixture_main_stg_payments p on p.order_id = o.order_id
group by 1, 2, 3
)
        SELECT * FROM (
        (SELECT order_id, revenue, 'actual' AS actual_or_expected FROM fixture_main_orders_actual)
        UNION ALL
        (SELECT order_id, revenue, 'expected' AS actual_or_expected FROM fixture_main_orders_expect)
        ) unit_test_diff
        ORDER BY order_id, revenue;
-- created_at: 2026-12-13T11:08:02.264002+00:00
-- finished_at: 2026-12-13T11:08:02.264812+00:00
-- elapsed: 810us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

  
    
    
    create  table
      "fixture"."main"."orders__dbt_tmp"
  
    as (
      select
    o.order_id,
    o.customer,
    o.status,
    coalesce(sum(p.amount), 0) as revenue
from "fixture"."main"."stg_orders" o
left join "fixture"."main"."stg_payments" p on p.order_id = o.order_id
group by 1, 2, 3
    );
  
    
  ;
-- created_at: 2026-12-13T11:08:02.265035+00:00
-- finished_at: 2026-12-13T11:08:02.265176+00:00
-- elapsed: 141us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

    SELECT index_name
    FROM duckdb_indexes()
    WHERE schema_name = 'main'
      AND table_name = 'orders'
  ;
-- created_at: 2026-12-13T11:08:02.265371+00:00
-- finished_at: 2026-12-13T11:08:02.265505+00:00
-- elapsed: 134us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

    SELECT COUNT(*) as remaining_indexes
    FROM duckdb_indexes()
    WHERE schema_name = 'main'
      AND table_name = 'orders'
  ;
-- created_at: 2026-12-13T11:08:02.265920+00:00
-- finished_at: 2026-12-13T11:08:02.266078+00:00
-- elapsed: 158us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter table "fixture"."main"."orders" rename to "orders__dbt_backup";
-- created_at: 2026-12-13T11:08:02.266438+00:00
-- finished_at: 2026-12-13T11:08:02.266560+00:00
-- elapsed: 122us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */
alter table "fixture"."main"."orders__dbt_tmp" rename to "orders";
-- created_at: 2026-12-13T11:08:02.267219+00:00
-- finished_at: 2026-12-13T11:08:02.267370+00:00
-- elapsed: 151us
-- outcome: success
-- dialect: duckdb
-- node_id: model.loupe_fixture.orders
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "model.loupe_fixture.orders", "profile_name": "loupe_fixture", "target_name": "dev"} */

      drop table if exists "fixture"."main"."orders__dbt_backup" cascade
    ;
-- created_at: 2026-12-13T11:08:02.268835+00:00
-- finished_at: 2026-12-13T11:08:02.269060+00:00
-- elapsed: 225us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.not_null_orders_order_id.cf6c17daed
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.not_null_orders_order_id.cf6c17daed", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    



select order_id
from "fixture"."main"."orders"
where order_id is null



  
  
      
    ) dbt_internal_test;
-- created_at: 2026-12-13T11:08:02.270251+00:00
-- finished_at: 2026-12-13T11:08:02.270626+00:00
-- elapsed: 375us
-- outcome: success
-- dialect: duckdb
-- node_id: test.loupe_fixture.relationships_orders_order_id__order_id__ref_stg_orders_.33e869d613
-- query_id: not available
-- desc: execute adapter call
/* {"app": "dbt", "dbt_version": "2.0.0", "node_id": "test.loupe_fixture.relationships_orders_order_id__order_id__ref_stg_orders_.33e869d613", "profile_name": "loupe_fixture", "target_name": "dev"} */

    
    select
      count(*) as failures,
      count(*) != 0 as should_warn,
      count(*) != 0 as should_error
    from (
      
    
  
    
    

with child as (
    select order_id as from_field
    from "fixture"."main"."orders"
    where order_id is not null
),

parent as (
    select order_id as to_field
    from "fixture"."main"."stg_orders"
)

select
    from_field

from child
left join parent
    on child.from_field = parent.to_field

where parent.to_field is null



  
  
      
    ) dbt_internal_test;
