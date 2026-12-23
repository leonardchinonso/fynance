import { Document, Page, StyleSheet, Text, View } from "@react-pdf/renderer"
import { Line, Section, styles as packStyles } from "./tax_pack_document"
import type { TaxSummaryPack } from "./tax_summary_data"

const styles = StyleSheet.create({
  finalRow: {
    flexDirection: "row",
    justifyContent: "space-between",
    marginTop: 12,
    paddingTop: 6,
    borderTop: "1.5pt solid #1a1a1a",
    fontSize: 11,
    fontWeight: 700,
  },
  dueBy: { fontSize: 9, color: "#444", marginTop: 2 },
  note: { fontSize: 7, color: "#666", marginTop: 14 },
  right: { textAlign: "right" },
})

function AmountLine({ label, value, bold = false }: { label: string; value: string | null; bold?: boolean }) {
  return <Line label={label} value={value ?? "-"} bold={bold} />
}

export function TaxSummaryDocument({ summary }: { summary: TaxSummaryPack }) {
  const { capitalGains, incomeTaxSettlement: settlement, final } = summary
  return (
    <Document title={`${summary.title} - ${summary.profileName}`} author="fynance">
      <Page size="A4" style={packStyles.page}>
        <Text style={packStyles.h1}>{summary.title}</Text>
        <Text style={packStyles.meta}>
          {summary.profileName} · {summary.period}
        </Text>

        <Section title="Income received">
          {summary.income.map((r) => <AmountLine key={r.label} label={r.label} value={r.amount} />)}
          <AmountLine label="Total income" value={summary.totalIncome} bold />
        </Section>

        <Section title="Income tax">
          <View style={packStyles.tableHeader}>
            <Text style={{ flex: 3 }}>Income and band</Text>
            <Text style={[{ flex: 1.3 }, styles.right]}>Amount</Text>
            <Text style={[{ flex: 0.7 }, styles.right]}>Rate</Text>
            <Text style={[{ flex: 1.3 }, styles.right]}>Tax</Text>
          </View>
          {summary.bands.map((b, i) => (
            <View key={`${b.label}-${i}`} style={packStyles.tableRow} wrap={false}>
              <Text style={{ flex: 3 }}>{b.label}</Text>
              <Text style={[{ flex: 1.3 }, styles.right]}>{b.amount}</Text>
              <Text style={[{ flex: 0.7 }, styles.right]}>{b.rate}</Text>
              <Text style={[{ flex: 1.3 }, styles.right]}>{b.tax}</Text>
            </View>
          ))}
          <View style={{ marginTop: 6, paddingHorizontal: 4 }}>
            <AmountLine label="Income tax charged" value={summary.incomeTaxCharged} bold />
            <AmountLine label="Less: tax deducted" value={summary.taxDeducted} />
            <AmountLine label={settlement.label} value={settlement.amount ?? ""} bold />
          </View>
        </Section>

        {summary.class4 !== null && (
          <Section title="National Insurance">
            <AmountLine label="Class 4 National Insurance" value={summary.class4} />
          </Section>
        )}

        <Section title="Capital gains">
          {capitalGains.kind === "computed" ? (
            <>
              <AmountLine label="Capital gains taxable" value={capitalGains.taxableGain} />
              <AmountLine label="Capital gains tax" value={capitalGains.tax} />
            </>
          ) : (
            <Text style={packStyles.label}>{capitalGains.text}</Text>
          )}
        </Section>

        {summary.paymentsOnAccount !== null && (
          <View style={{ marginTop: 6 }}>
            <AmountLine label="Less: payments on account already made" value={summary.paymentsOnAccount} />
          </View>
        )}

        <View style={styles.finalRow} wrap={false}>
          <Text>{final.label}</Text>
          <Text>{final.amount}</Text>
        </View>
        {final.dueBy && <Text style={styles.dueBy}>Due by {final.dueBy}</Text>}

        <Text style={styles.note}>{summary.footnote}</Text>
      </Page>
    </Document>
  )
}
