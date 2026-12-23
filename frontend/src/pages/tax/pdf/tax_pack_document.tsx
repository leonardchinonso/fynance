import { Document, Page, StyleSheet, Text, View } from "@react-pdf/renderer"
import type { ReactNode } from "react"
import type { ComputationPack, EmployerPack, RsuVestLine, TaxPack } from "./tax_pack_data"
import { fmt } from "./pdf_format"

export const styles = StyleSheet.create({
  page: { padding: 36, paddingBottom: 48, fontFamily: "Helvetica", fontSize: 10, color: "#1a1a1a" },
  h1: { fontSize: 18, fontWeight: 700, marginBottom: 4 },
  h2: { fontSize: 13, fontWeight: 700, marginTop: 16, marginBottom: 6 },
  h3: { fontSize: 11, fontWeight: 700, marginTop: 10, marginBottom: 4 },
  meta: { fontSize: 9, color: "#555" },
  row: { flexDirection: "row", justifyContent: "space-between", marginBottom: 2 },
  label: { color: "#444" },
  bold: { fontWeight: 700 },
  tableHeader: {
    flexDirection: "row",
    backgroundColor: "#f2f2f2",
    borderBottom: "1pt solid #d4d4d4",
    paddingVertical: 4,
    paddingHorizontal: 4,
    fontSize: 9,
    fontWeight: 700,
  },
  tableRow: {
    flexDirection: "row",
    borderBottom: "1pt solid #eee",
    paddingVertical: 3,
    paddingHorizontal: 4,
    fontSize: 9,
  },
  totalRow: {
    flexDirection: "row",
    borderTop: "1pt solid #999",
    paddingVertical: 3,
    paddingHorizontal: 4,
    fontSize: 9,
    fontWeight: 700,
  },
  footnote: { fontSize: 8, color: "#666", marginTop: 6 },
  ok: { color: "#1f7a3d" },
  attention: { color: "#b3261e" },
  warning: {
    marginTop: 6,
    padding: 8,
    backgroundColor: "#fff4e5",
    border: "1pt solid #f0b37e",
    borderRadius: 3,
  },
  warningText: { fontSize: 9, color: "#7a4f01", marginBottom: 2 },
  footer: {
    position: "absolute",
    left: 36,
    right: 36,
    bottom: 18,
    fontSize: 8,
    color: "#888",
    textAlign: "center",
  },
})

const RSU_STATUS_LABEL: Record<RsuVestLine["status"], string> = {
  unlinked: "Not linked",
  matched: "Matched",
  mismatch: "Mismatch",
}

export function Line({ label, value, bold = false }: { label: string; value: string; bold?: boolean }) {
  return (
    <View style={styles.row}>
      <Text style={[styles.label, bold ? styles.bold : {}]}>{label}</Text>
      <Text style={bold ? styles.bold : {}}>{value}</Text>
    </View>
  )
}

export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <View>
      <Text style={styles.h2}>{title}</Text>
      {children}
    </View>
  )
}

function Computation({ computation }: { computation: ComputationPack }) {
  const { balance } = computation
  return (
    <View>
      <Section title="Working">
        {computation.steps.map((s, i) => {
          const strong = s.kind === "subtotal" || s.kind === "total"
          return (
            <View key={`${s.label}-${i}`} style={styles.row} wrap={false}>
              <Text style={[styles.label, strong ? styles.bold : {}]}>
                {s.label}
                {s.detail ? ` (${s.detail})` : ""}
              </Text>
              <Text style={strong ? styles.bold : {}}>{s.amount ?? "-"}</Text>
            </View>
          )
        })}
      </Section>

      <Section title="Income items">
        <View style={styles.tableHeader}>
          <Text style={{ flex: 3 }}>Item</Text>
          <Text style={{ flex: 1.5 }}>Treatment</Text>
          <Text style={{ flex: 1, textAlign: "right" }}>Amount</Text>
        </View>
        {computation.items.map((it, i) => (
          <View key={`${it.label}-${i}`} style={styles.tableRow} wrap={false}>
            <Text style={{ flex: 3 }}>
              {it.label}
              {it.note ? ` - ${it.note}` : ""}
            </Text>
            <Text style={{ flex: 1.5 }}>{it.excluded ? "Excluded" : it.treatment}</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>{it.amount}</Text>
          </View>
        ))}
      </Section>

      {computation.slices.length > 0 && (
        <Section title="Tax by band">
          <View style={styles.tableHeader}>
            <Text style={{ flex: 2 }}>Income</Text>
            <Text style={{ flex: 2.5 }}>Band</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Amount</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Rate</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Tax</Text>
          </View>
          {computation.slices.map((s, i) => (
            <View key={`${s.band}-${i}`} style={styles.tableRow} wrap={false}>
              <Text style={{ flex: 2 }}>{s.income}</Text>
              <Text style={{ flex: 2.5 }}>{s.band}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{s.amount}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{s.rate}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{s.tax}</Text>
            </View>
          ))}
        </Section>
      )}

      <Section title="Tax paid and balance">
        <Text style={styles.label}>{computation.cgtLine}</Text>
        {computation.taxPaid.map((p) => <Line key={p.label} label={p.label} value={p.amount} />)}
        <Line label="Total tax paid" value={computation.totalPaid} />
        <Line
          label={balance.dueBy ? `${balance.label} (by ${balance.dueBy})` : balance.label}
          value={balance.amount}
          bold
        />
      </Section>

      <View style={{ marginTop: 6 }}>
        <Text style={styles.footnote}>{computation.paymentsOnAccountLine}</Text>
        {computation.studentLoanLine && <Text style={styles.footnote}>{computation.studentLoanLine}</Text>}
      </View>

      {computation.warnings.length > 0 && (
        <View style={styles.warning}>
          {computation.warnings.map((w, i) => (
            <Text key={i} style={styles.warningText}>- {w}</Text>
          ))}
        </View>
      )}
      {computation.notes.map((n) => <Text key={n} style={styles.footnote}>{n}</Text>)}
    </View>
  )
}

function PayslipTable({ employer }: { employer: EmployerPack }) {
  const { columns, rows, totals, currency } = employer
  const dateFlex = 1.6
  return (
    <View>
      <View style={styles.tableHeader} fixed>
        <Text style={{ flex: dateFlex }}>Pay date</Text>
        {columns.map((c) => (
          <Text key={c.lineType} style={{ flex: 1, textAlign: "right" }}>{c.label}</Text>
        ))}
      </View>
      {rows.map((r, i) => (
        <View key={`${r.label}-${i}`} style={styles.tableRow} wrap={false}>
          <Text style={{ flex: dateFlex }}>{r.label}</Text>
          {r.cells.map((c, j) => (
            <Text key={columns[j].lineType} style={{ flex: 1, textAlign: "right" }}>
              {c === null ? "-" : fmt(c, currency)}
            </Text>
          ))}
        </View>
      ))}
      <View style={styles.totalRow} wrap={false}>
        <Text style={{ flex: dateFlex }}>Total</Text>
        {totals.map((t, j) => (
          <Text key={columns[j].lineType} style={{ flex: 1, textAlign: "right" }}>
            {t === null ? "-" : fmt(t, currency)}
          </Text>
        ))}
      </View>
    </View>
  )
}

function Employer({ employer }: { employer: EmployerPack }) {
  const { currency, p60, bankLinked, rsu } = employer
  return (
    <View>
      <Text style={styles.h3}>
        {employer.name}
        {employer.payeReference ? `  (PAYE ${employer.payeReference})` : ""}
      </Text>
      <Line label="Pay (SA102 box 1)" value={fmt(employer.boxPay, currency)} />
      <Line label="Tax (SA102 box 2)" value={fmt(employer.boxTax, currency)} />
      {employer.studentLoan && <Line label="Student loan" value={fmt(employer.studentLoan, currency)} />}
      {p60 ? (
        <>
          <Line label={`P60 pay (${p60.status})`} value={`${fmt(p60.pay, currency)}, difference ${fmt(p60.payDifference, currency)}`} />
          <Line label="P60 tax" value={`${fmt(p60.tax, currency)}, difference ${fmt(p60.taxDifference, currency)}`} />
        </>
      ) : (
        <Line label="P60" value="Not recorded" />
      )}
      {employer.rows.length === 0 ? (
        <Text style={styles.footnote}>No payslips recorded for this tax year.</Text>
      ) : (
        <>
          <Text style={styles.footnote}>
            {bankLinked.linked} of {bankLinked.total} payslips linked to a bank credit.
          </Text>
          <PayslipTable employer={employer} />
        </>
      )}
      {rsu.length > 0 && (
        <View wrap={false}>
          <Text style={styles.h3}>RSU vests</Text>
          <View style={styles.tableHeader}>
            <Text style={{ flex: 1 }}>Month</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Taxed as pay</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Vest event value</Text>
            <Text style={{ flex: 1, textAlign: "right" }}>Link</Text>
          </View>
          {rsu.map((v, i) => (
            <View key={`${v.month}-${i}`} style={styles.tableRow}>
              <Text style={{ flex: 1 }}>{v.month || "-"}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{fmt(v.vestValue, currency)}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{v.eventValue === null ? "-" : fmt(v.eventValue, currency)}</Text>
              <Text style={{ flex: 1, textAlign: "right" }}>{RSU_STATUS_LABEL[v.status]}</Text>
            </View>
          ))}
        </View>
      )}
    </View>
  )
}

export function TaxPackDocument({ pack }: { pack: TaxPack }) {
  const cur = pack.currency
  const footerText = ({ pageNumber, totalPages }: { pageNumber: number; totalPages: number }) =>
    `Generated by fynance · ${pack.taxYear} · Page ${pageNumber} of ${totalPages}`
  return (
    <Document title={`Tax return pack ${pack.taxYear} - ${pack.profileName}`} author="fynance">
      <Page size="A4" orientation="landscape" style={styles.page} wrap>
        <Text style={styles.footer} fixed render={footerText} />
        <Text style={styles.h1}>Tax computation {pack.taxYear}</Text>
        <Text style={styles.meta}>
          {pack.profileName} · {pack.startDate} to {pack.endDate} · Generated {pack.generatedAt}
        </Text>
        {pack.computation ? (
          <Computation computation={pack.computation} />
        ) : (
          <View style={styles.warning}>
            <Text style={styles.warningText}>{pack.computationError}</Text>
          </View>
        )}
      </Page>
      <Page size="A4" orientation="landscape" style={styles.page} wrap>
        <Text style={styles.footer} fixed render={footerText} />
        <Text style={styles.h1}>Tax return pack {pack.taxYear}</Text>
        <Text style={styles.meta}>
          {pack.profileName} · {pack.startDate} to {pack.endDate} · Generated {pack.generatedAt}
        </Text>

        <Section title="Readiness">
          {pack.readiness.map((r) => (
            <View key={r.label} style={styles.row} wrap={false}>
              <Text style={styles.label}>{r.label}: {r.detail}</Text>
              <Text style={r.ok ? styles.ok : styles.attention}>{r.ok ? "OK" : "Needs attention"}</Text>
            </View>
          ))}
        </Section>

        <Section title="Missing or needs attention">
          {pack.attention.length === 0 ? (
            <Text>Nothing outstanding.</Text>
          ) : (
            <View style={styles.warning}>
              {pack.attention.map((a, i) => (
                <Text key={i} style={styles.warningText}>- {a}</Text>
              ))}
            </View>
          )}
        </Section>

        {pack.employers.length > 0 && (
          <Section title="Employment">
            {pack.employers.map((e) => <Employer key={e.sourceId} employer={e} />)}
          </Section>
        )}

        {pack.selfEmployment.length > 0 && (
          <Section title="Self-employment">
            {pack.selfEmployment.map((s) => (
              <Line
                key={s.name}
                label={`${s.name} (${s.monthsWithSales} ${s.monthsWithSales === 1 ? "month" : "months"} of sales)`}
                value={`Turnover ${fmt(s.turnover, cur)}, expenses ${fmt(s.totalExpenses, cur)}, net profit ${fmt(s.netProfit, cur)}`}
              />
            ))}
          </Section>
        )}

        <Section title="Interest">
          {pack.interest.accounts.length === 0 ? (
            <Text>No interest totals for this tax year.</Text>
          ) : (
            <View wrap={false}>
              <View style={styles.tableHeader}>
                <Text style={{ flex: 2 }}>Account</Text>
                <Text style={{ flex: 1, textAlign: "right" }}>Taxable</Text>
                <Text style={{ flex: 1, textAlign: "right" }}>Tax-free</Text>
              </View>
              {pack.interest.accounts.map((a) => (
                <View key={a.account_id} style={styles.tableRow}>
                  <Text style={{ flex: 2 }}>
                    {a.account_name}
                    {a.joint_share_of > 1 ? ` (1/${a.joint_share_of} share)` : ""}
                  </Text>
                  <Text style={{ flex: 1, textAlign: "right" }}>{fmt(a.taxable, cur)}</Text>
                  <Text style={{ flex: 1, textAlign: "right" }}>{fmt(a.non_taxable, cur)}</Text>
                </View>
              ))}
              <View style={styles.totalRow}>
                <Text style={{ flex: 2 }}>Total</Text>
                <Text style={{ flex: 1, textAlign: "right" }}>{fmt(pack.interest.taxableTotal, cur)}</Text>
                <Text style={{ flex: 1, textAlign: "right" }}>{fmt(pack.interest.nonTaxableTotal, cur)}</Text>
              </View>
            </View>
          )}
        </Section>

        <Section title="Gift Aid">
          <Line label="Gift Aid donations" value={fmt(pack.donations.giftAid, cur)} />
          <Line label="Donations not Gift Aid" value={fmt(pack.donations.nonGiftAid, cur)} />
        </Section>

        <Section title="Capital gains">
          {pack.cgt ? (
            <View wrap={false}>
              <Line label="Number of disposals" value={String(pack.cgt.disposalCount)} />
              <Line label="Disposal proceeds" value={fmt(pack.cgt.summary.total_proceeds, pack.cgt.summary.base_currency)} />
              <Line label="Allowable costs" value={fmt(pack.cgt.summary.total_allowable_costs, pack.cgt.summary.base_currency)} />
              <Line label="Gains in the year, before losses" value={fmt(pack.cgt.summary.total_gains, pack.cgt.summary.base_currency)} />
              <Line label="Losses in the year" value={fmt(pack.cgt.summary.total_losses, pack.cgt.summary.base_currency)} />
              <Line label="Net gain/loss in the year" value={fmt(pack.cgt.summary.net_gain_loss, pack.cgt.summary.base_currency)} bold />
            </View>
          ) : (
            <Text>Capital gains figures not available.</Text>
          )}
          <Text style={styles.footnote}>
            Full disposal schedule and S104 pool workings are in the Capital gains report under Reports.
          </Text>
        </Section>
      </Page>
    </Document>
  )
}
