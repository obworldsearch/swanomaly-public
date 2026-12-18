import { ListSkeleton } from "@/components/Skeletons";

export default function Loading() {
  return <ListSkeleton label="Loading the supply figures" rows={8} cols={3} />;
}
