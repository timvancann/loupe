select
    o.order_id,
    o.customer,
    o.status,
    coalesce(sum(p.amount), 0) as revenue
from {{ ref('stg_orders') }} o
left join {{ ref('stg_payments') }} p on p.order_id = o.order_id
group by 1, 2, 3
