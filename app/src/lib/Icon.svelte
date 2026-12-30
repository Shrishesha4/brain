<script lang="ts">
  const paths = {
    search: "M7 12.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11ZM11 11l3.5 3.5",
    ask: "M2 3.5h12v8H7.5L4 14.2v-2.7H2z",
    settings: "M2 4.5h6M12 4.5h2M2 11.5h2M8 11.5h6M10 6.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM6 13.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z",
    back: "M10 3 5 8l5 5",
    folder: "M1.8 3.5h4.4l1.5 1.8h6.5v7.4H1.8z",
    storage: "M2 9.5h12v4H2zM2 9.5l2-7h8l2 7M11.5 11.5h.01",
    plus: "M8 3v10M3 8h10",
  };
  let { name }: { name: keyof typeof paths } = $props();
</script>

<svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={paths[name]} /></svg>
